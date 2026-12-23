# Chapter 9 · Symbols and Annotations

Some drawings are not made of things. The symbol for a saw in a process diagram, the
legend in the corner of a plan, the dimension line between two stations, a note on a
leader that says when a sensor was last cleaned: none of these has state in the model.
They have an appearance that someone designed, often in a drawing program, and they
must look right: thin lines crisp at any zoom, text properly shaped, curves that are
curves.

Chapter 8 drew the line itself, the parts that the model has: stations, conveyors,
buffers and sensors, each a lyon shape on the model's own entity. This chapter adds
what the drawing *says*: standard symbols loaded from SVG files, labels that stay sharp
when an operator zooms in, dimension lines and notes, a legend and a scale bar. The
twin's schematic needs both halves.

The plan for this chapter was a vector renderer, Vello, through the `bevy_vello` crate.
It had no release for Bevy 0.20 when the chapter was written, and no work toward one,
so the chapter took another road, which needs no Bevy crate besides the one Chapter 8
already uses: `usvg` parses and simplifies SVG files, lyon's tessellator turns their
paths into meshes, and `resvg` rasterizes what a mesh cannot show. None of the three
depends on Bevy, and you will see that the road has advantages of its own: the symbols
are ordinary meshes, so they layer, pick and recolor exactly like Chapter 8's shapes.
`bevy_vello` was released for Bevy 0.20 on 7 December 2026, and the chapter now takes
both roads: the meshes first, since the twin's schematic is built on them, and then the
same symbols and labels drawn by Vello, with what that changes and what it costs.

**In this chapter you will learn:**

- what a vector renderer, a tessellator and a rasterizer each do with a drawing, and
  what each costs in resolution
- how `usvg` simplifies an SVG file to groups and paths, and how an asset loader turns
  those paths into meshes
- how to place, recolor, animate and pick symbols, with parts that are entities of
  their own
- why `Text2d` blurs under a zoomed camera, and two ways to keep labels sharp
- when to rasterize instead, with `resvg`, and what that costs
- how to draw annotations in world space and keys in screen space
- how to draw the same symbols and labels with Vello, where Vello's drawings stand
  among Bevy's, and what a frame costs either way

## Three ways to draw a vector drawing

A vector drawing is a list of shapes: paths made of lines and curves, filled or stroked
with a color or a gradient, perhaps clipped, blurred or masked, and text, which is
paths too, once a font has turned the letters into outlines. A screen shows pixels,
so at some point every shape becomes pixels. *When* that happens is the difference
between three kinds of tools.

- A **vector renderer** keeps the drawing as a list and rasterizes it every frame, at
  exactly the size it covers on the screen. Vello does this on the GPU, in compute
  shaders: you give it a *scene*, a recording of fill, stroke, clip and glyph commands,
  and it computes each pixel's coverage. Every feature the renderer supports survives,
  gradients included, and the result is sharp at any zoom, because the zoom is part of
  every frame's work.
- A **tessellator** turns each path into triangles once, as Chapter 8 showed with lyon.
  The GPU then draws those triangles like any mesh, at any size. Straight edges stay
  straight at any zoom; curves stay within the tessellation's tolerance; edges are
  antialiased by the camera's multisampling. What a triangle cannot hold is lost: a
  color can vary only from vertex to vertex, so gradients, blurs and masks have no
  place in a mesh.
- A **rasterizer** turns the drawing into an image once, on the CPU. `resvg` does this
  with every SVG feature. The image is sharp at one size, and blurs or turns blocky
  when magnified beyond it, as any texture does.

| Tool | Becomes pixels | Sharp under zoom | SVG features | In Bevy, a symbol is |
|---|---|---|---|---|
| Vello | every frame, on the GPU | yes | most; not filters, masks or patterns | drawn over its camera's meshes |
| lyon (tessellation) | every frame, from fixed triangles | yes, within a tolerance | paths, fills, strokes | a mesh entity |
| resvg (rasterization) | once, on the CPU | up to its resolution | all | a sprite with an image |

The last column matters as much as the others, and it is where this chapter's road
differs most from Vello's. A tessellated symbol is a `Mesh2d` like Chapter 8's shapes:
it sorts by `z` among them, mesh picking hits its triangles, and a material tints it.
How `bevy_vello` places its drawings among Bevy's own is the question the plan asked
first about using both; the section on Vello near the end of this chapter answers it,
with the chapter's symbols drawn both ways.

## SVG, simplified by usvg

SVG is the drawing format every drawing program exports: an XML document with shapes
(`rect`, `circle`, `polygon`, `path`), groups (`g`) with transforms and opacity, styles
written as attributes or as CSS, references (`use`), gradients, patterns, clip paths,
masks, filters, embedded images and text. Its full specification is large, and a file
from a drawing program uses more of it than you would think: a rectangle with rounded
corners, a style inherited from a group three levels up, a transform on a `use` of a
symbol defined elsewhere.

`usvg` is a parser that does that work once: it reads an SVG document and returns a
*simplified* tree with four kinds of node. A **group** has a transform, an opacity and,
optionally, a clip path, a mask and filters, and keeps the `id` of the element it came
from. A **path** has its geometry (lines and quadratic and cubic Bézier curves only:
every rectangle, circle and arc has become path segments), a resolved fill and stroke,
and its absolute transform. An **image** is an embedded picture. A **text** node has its
spans, and also its glyphs laid out with a font and converted to paths. Styles, CSS,
`use` references and units are resolved. What is left is easy to walk.

The chapter's crate is `code/crates/ch09-symbols/`:

```toml
# SVG, parsed and simplified: shapes become paths, styles and transforms are
# resolved, and text becomes outlines (feature `text`). Without the default
# features, it has no font database and reads no system fonts: the crate's
# font resolver gives it the book's font.
usvg = { version = "0.51.0", default-features = false, features = ["text"] }
# The same documents rasterized on the CPU, with every SVG feature.
resvg = { version = "0.51.0", default-features = false, features = ["text"] }
# lyon's tessellator, through Chapter 8's crate (`tess`), and its shapes for
# the annotations: 0.18 is the release line for Bevy 0.20.
bevy_prototype_lyon = "0.18.0"
```

`usvg` and `resvg` share their version, 0.51.0, of 7 December 2026; neither depends on
Bevy, so neither waits for a Bevy release. Since 0.51, usvg asks for fonts through a
trait, `FontResolver`, and only when a text needs one: `select_font` picks a face for a
text's font (its families, weight, style and stretch), `select_fallback` a face for a
character the chosen one lacks, and `load` returns a face's data, by a key the resolver
chose, a `FontKey`. The resolver over a font database, `FontdbResolver`, and with it the
system's fonts, comes with the default features (`fontdb`, which `system-fonts`
implies); the crate turns them off, and usvg then has no fonts at all. A drawing whose
labels changed with the machine that opens it is a poor engineering document, so the
crate's resolver knows one font, Fira Mono, compiled into the program, and nothing
else:

```rust
/// The book's font for drawings, Fira Mono (SIL Open Font License), compiled
/// into the program: usvg lays out SVG text with it, the outline labels use
/// it, and so does `Text2d` in the comparisons.
pub const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/FiraMono-Medium.ttf");

/// The family name SVG files use for it: `font-family="Fira Mono"`.
pub const FONT_FAMILY: &str = "Fira Mono";

/// The fonts usvg may use: the book's font and nothing else, so that every
/// machine lays text out the same way. It stands for its family and for the
/// generic `monospace` and `sans-serif`; text in any other family finds no
/// font, and usvg leaves it out with a warning.
#[derive(Clone, Copy, Debug, Default)]
pub struct BookFont;

impl BookFont {
    /// The key of the one face there is, which usvg hands back to `load`.
    const KEY: usvg::FontKey = usvg::FontKey(0);
}

impl usvg::FontResolver for BookFont {
    fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
        font.families()
            .iter()
            .any(|family| match family {
                usvg::FontFamily::Named(name) => name == FONT_FAMILY,
                usvg::FontFamily::Monospace | usvg::FontFamily::SansSerif => true,
                _ => false,
            })
            .then_some(Self::KEY)
    }

    fn select_fallback(
        &self,
        _: char,
        _: &usvg::Font,
        _: &[usvg::FontKey],
    ) -> Option<usvg::FontKey> {
        // A character the font lacks has no other font to come from.
        None
    }

    fn load(&self, key: usvg::FontKey) -> Option<usvg::FontData> {
        // The compiled-in bytes, shared, not copied.
        (key == Self::KEY).then(|| usvg::FontData::new(FONT_BYTES, 0))
    }
}
```

The one face stands for its family's name and for the generic families `monospace` and
`sans-serif`, and for nothing else: text in a serif family, or in a font the program
does not have, is left out with a warning in the log ("No match for 'serif'
font-family."), not drawn in a font nobody chose. `load` hands usvg the compiled-in
bytes without copying them, and usvg asks for a face's data at most once per document.
Fira Mono is also the family of Bevy's built-in default font (a subset of it), which
keeps the comparisons in this chapter fair. Parsing is one call, with the options, in
which the crate names the family for text that names none, and the resolvers, through
which usvg reaches what a document refers to outside itself, fonts and the files of
`<image>` elements:

```rust
/// Parses an SVG document with the given fonts. usvg resolves styles,
/// `use` references and transforms, converts every shape (rectangles,
/// circles, polygons) to a path and every text to glyph outlines, and keeps
/// each `<g>` with its `id`.
pub fn parse(
    bytes: &[u8],
    fonts: &dyn usvg::FontResolver,
) -> Result<usvg::Tree, usvg::Error> {
    let options = usvg::Options {
        font_family: crate::FONT_FAMILY.into(),
        ..default()
    };
    let resolvers = usvg::Resolvers {
        font: fonts,
        ..default()
    };
    usvg::Tree::from_data(bytes, &options, &resolvers)
}
```

### The book's symbols

Standard symbols for production equipment exist: ISO 14617 for diagrams in general, ISO
10628 for flow diagrams of process plants, and most companies keep a library of their
own. The standards' drawings cannot be shipped with a book, so the chapter draws its
own: a saw, a mill, a drill, a washer and an inspection, one per station type of the
twin, in `assets/symbols/`, plus a tank that uses what a mesh cannot show. Each is a
64-unit square of line art in one ink. The washer's file shows the conventions:

```xml
<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <!-- A washer: a spray bar with three nozzles over a basin, and a
       blower that dries the parts (part-fan, which turns). Drawn for
       this book. -->
  <g fill="none" stroke="#1f2328" stroke-width="2.5" stroke-linejoin="round" stroke-linecap="round">
    <path d="M 6 8 L 40 8 M 12 8 L 12 14 M 23 8 L 23 14 M 34 8 L 34 14"/>
    <path d="M 12 18 L 9 30 M 12 18 L 15 30 M 23 18 L 20 30 M 23 18 L 26 30 M 34 18 L 31 30 M 34 18 L 37 30" stroke-width="1.5" stroke-dasharray="2.5 2"/>
    <path d="M 4 34 L 8 56 L 40 56 L 44 34"/>
    <path d="M 7 44 Q 13 40 19 44 T 31 44 T 42 44" stroke-width="1.5"/>
    <circle cx="53" cy="20" r="9"/>
    <path d="M 53 29 L 53 56 M 46 56 L 60 56"/>
  </g>
  <g id="part-fan" fill="#1f2328" stroke="none">
    <path d="M 53 20 C 51 15 53 12 56 13 C 57 16 55 18 53 20 Z"/>
    <path d="M 53 20 C 58 21 59 24 57 26 C 54 25 54 22 53 20 Z"/>
    <path d="M 53 20 C 50 24 47 24 46 21 C 48 19 51 19 53 20 Z"/>
  </g>
</svg>
```

Two things in it matter to the loader. The spray lines are dashed (`stroke-dasharray`),
which lyon's stroke tessellator cannot do by itself. And the fan's blades are in a group
whose `id` starts with `part-`: the convention by which the loader makes a part of a
symbol into an entity of its own, so that a system can turn it. The inspection symbol
has text, the letters QC, which usvg converts to outlines with the book's font.

## A loader for symbols

The loader follows Chapter 7's: it reads the file through the asset server, builds
meshes as labeled sub-assets, and keeps a little information about what it did. Its
settings say how fine the curves are and whether the symbol keeps its colors:

```rust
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
```

The tolerance is in the drawing's units, as in Chapter 8. A symbol 64 units wide shown
at 64 pixels has an error of a fiftieth of a pixel at the default, 0.02; magnified to
400 pixels, an eighth, which nobody sees.

The asset holds the meshes, the drawing's size, a few numbers, the list of features it
could not draw as written, and the parsed tree, which a rasterizer can use later:

```rust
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
    /// The parsed document, for a rasterizer (`raster`).
    pub tree: Arc<usvg::Tree>,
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
```

### From paths to triangles

`tessellate` walks the tree and fills two kinds of buffer: one for the symbol's body,
and one per part. Groups are walked recursively; a group named `part-...` starts a new
part, whose pivot is the middle of its bounding box; text is walked through its
flattened outlines; an image is reported and skipped:

```rust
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
                        let pivot = g.abs_bounding_box().map_or(layer.pivot, |r| {
                            Vec2::new(
                                r.x() + r.width() / 2.0,
                                r.y() + r.height() / 2.0,
                            )
                        });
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
```

`check` is where the loader admits its limits. A filter, a clip path, a mask or a blend
mode is something a mesh with vertex colors cannot do, and rather than fail, the loader
draws the group without it and records a line. A group's opacity is multiplied into
each path's color, which is exact as long as the group's paths do not overlap: SVG
composites a translucent group as a whole, and two overlapping paths of one group would
otherwise show their overlap.

A path is filled, then stroked, or the other way around if its `paint-order` says so,
each tessellated by lyon into the layer's buffers with the paint's color in every
vertex, as lyon's own shapes do:

```rust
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
```

Three details deserve a word. The fill rule, nonzero or even-odd, decides which parts of
a self-intersecting path are inside; lyon has both. Dashes come from tiny-skia, the
geometry library usvg brings along: `Path::dash` cuts a path into its dashes, and lyon
strokes each as a short open path. And a stroke's width scales with its transform, as in
SVG; the loader multiplies it by the square root of the transform's determinant, which is
exact for the uniform scales symbols use.

Colors are where a mesh shows its nature:

```rust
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
```

The GPU interpolates vertex colors linearly across each triangle, which could show a
linear gradient between two stops exactly, if the tessellation put vertices where the
gradient starts and ends; lyon puts them where the geometry needs them. The loader keeps
it simple and honest: a gradient becomes the average of its stops, and the asset says
so. With `monochrome`, every color becomes white with its opacity kept, so that a
material's color is the symbol's color, the trick of Chapter 8's stations.

The last step converts usvg's path segments into a lyon path, through the node's
absolute transform, around the layer's origin, and with SVG's downward y turned up:

```rust
/// A usvg path as a lyon path, through the node's transform, around
/// `origin` and with y up.
fn to_lyon(
    data: &tiny_skia_path::Path,
    transform: tiny_skia_path::Transform,
    origin: Vec2,
) -> tess::path::Path {
    let map = |mut p: tiny_skia_path::Point| {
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
```

### The asset loader

The loader itself parses, tessellates, logs each approximation as a warning, and adds
the meshes as labeled sub-assets, `Body` and `Part/<name>`:

```rust
/// Loads `.svg` files as `VectorSymbol`s; usvg lays their text out with
/// the book's font.
#[derive(TypePath)]
pub struct SymbolLoader;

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
        let tree = parse(&bytes, &BookFont)?;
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
            tree: Arc::new(tree),
        })
    }

    fn extensions(&self) -> &[&str] {
        &["svg"]
    }
}
```

Two tests pin down its behavior. The saw's blade is a part, centered on its hub, two
units above the drawing's middle because the hub is two units above it in the file:

```rust
/// A group whose id starts with `part-` becomes a mesh of its own, centered
/// on the middle of its bounding box: the saw's blade turns around its
/// hub, two units above the drawing's middle (SVG's y points down).
#[test]
fn a_named_group_becomes_a_part_around_its_pivot() {
    let symbol = svg::tessellate(&read("saw"), &SymbolSettings::default());
    assert_eq!(symbol.size, Vec2::splat(64.0));
    assert_eq!(symbol.parts.len(), 1);
    let (name, pivot, mesh) = &symbol.parts[0];
    assert_eq!(name, "blade");
    assert!(pivot.distance(Vec2::new(0.0, 2.0)) < 0.01, "pivot {pivot}");
    // The blade's vertices lie around its pivot, within its 22-unit teeth
    // and half the stroke.
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("no positions");
    };
    let farthest = positions
        .iter()
        .map(|p| Vec2::new(p[0], p[1]).length())
        .fold(0.0, f32::max);
    assert!((22.0..23.5).contains(&farthest), "farthest {farthest}");
    assert!(symbol.approximations.is_empty());
}
```

And the tank, drawn with two gradients and a drop shadow, is reported, not silently
flattened:

```rust
/// What a mesh cannot show is reported, not silently dropped.
#[test]
fn gradients_and_filters_are_reported() {
    let symbol = svg::tessellate(&read("tank"), &SymbolSettings::default());
    assert_eq!(
        symbol.approximations,
        [
            "a filter (blur, shadow): left out",
            "a linear gradient: drawn in the average of its stops",
        ]
    );
}
```

### What it costs

`ch09_symbol_costs` parses each symbol and tessellates it at three tolerances, then
rasterizes it and builds labels, which the later sections use:

```sh
cargo run -p ch09-symbols --example ch09_symbol_costs
```

```text
1. Parse with usvg, tessellate with lyon (median of 50)
   symbol   parse  tolerance  paths  vertices  triangles  tessellate
   saw       0.02 ms        0.1      6       265        247    0.011 ms
   saw       0.02 ms       0.02      6       405        387    0.015 ms
   saw       0.02 ms      0.005      6       713        695    0.022 ms
   ...
   wash      0.02 ms        0.1      9       386        326    0.018 ms
   wash      0.02 ms       0.02      9       724        664    0.027 ms
   wash      0.02 ms      0.005      9      1374       1314    0.045 ms
   ...

   What the tessellation could not draw as written:
   saw      parts: blade
   wash     parts: fan
   tank     a filter (blur, shadow): left out
   tank     a linear gradient: drawn in the average of its stops
```

A symbol costs a few hundred vertices and a few hundredths of a millisecond to parse
and tessellate, once, when it loads. After that it costs what any small mesh costs. A
quarter of the tolerance adds 75 to 90 % more vertices, a little less than the doubling
that Chapter 8's square-root rule predicts for curves, because straight segments cost the
same at any tolerance. The washer is the largest: its dashed spray lines become eighteen
short strokes, each with two round caps.

## Symbols in the world

A symbol is placed by an entity with a `Symbol` component, a handle to the asset. When
the asset is loaded, or reloaded because its file changed, a system gives the entity
its meshes as children, each with a material of its own:

```rust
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

fn spawn_symbols(
    symbols: Query<(Entity, &Symbol, Option<&SymbolSpawned>)>,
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
    for (entity, symbol, spawned) in &symbols {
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
            commands
                .spawn((
                    Mesh2d(mesh),
                    MeshMaterial2d(material.clone()),
                    SymbolMesh {
                        part: part.to_string(),
                        material,
                    },
                    Transform::from_translation(at.extend(z)),
                    ChildOf(entity),
                ))
                .id()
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
```

The material per mesh costs little and buys two things: a color per instance, and, with
the asset's parts, a transform per part. Hot reloading comes with the asset server
(Volume 1, Chapter 16): edit `wash.svg` in a drawing program while the program runs, and
the `Modified` event replaces the meshes. A test checks the shape of the result:

```rust
/// Loaded through the asset server, a symbol becomes a body and a part as
/// children of its entity, each with a material of its own.
#[test]
fn a_symbol_entity_gets_its_meshes_as_children() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<ColorMaterial>()
        .add_plugins(SymbolPlugin);
    let handle: Handle<VectorSymbol> = app
        .world()
        .resource::<AssetServer>()
        .load("symbols/wash.svg");
    let entity = app.world_mut().spawn(Symbol(handle)).id();
    for _ in 0..200 {
        app.update();
        if app.world().get::<SymbolSpawned>(entity).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.update();
    let spawned = app
        .world()
        .get::<SymbolSpawned>(entity)
        .expect("never spawned");
    assert_eq!(spawned.parts.len(), 1);
    let mut names: Vec<String> = app
        .world()
        .get::<Children>(entity)
        .unwrap()
        .iter()
        .map(|child| app.world().get::<SymbolMesh>(child).unwrap().part.clone())
        .collect();
    names.sort();
    assert_eq!(names, ["", "fan"]);
}
```

### On the line

`ch09_annotated_line` puts a symbol above every station of Chapter 8's line. The station
types are the stations' names here; the twin takes them from its view configuration. The
symbols are loaded monochrome, through a load builder with settings:

```rust
/// Every new station gets the symbol of its kind above its body, loaded
/// monochrome so that a material decides its color. The symbol is a child,
/// so it moves with the station, and a click on it bubbles up to the
/// station.
fn add_symbols(
    stations: Query<(Entity, &Station), Added<Station>>,
    asset_server: Res<AssetServer>,
    mut commands: Commands,
) {
    for (entity, station) in &stations {
        let path = format!("symbols/{}.svg", station.name.to_lowercase());
        let symbol = asset_server
            .load_builder()
            .with_settings(|settings: &mut SymbolSettings| settings.monochrome = true)
            .load(path);
        commands.spawn((
            Symbol(symbol),
            Transform::from_xyz(0.0, 85.0, 0.3),
            ChildOf(entity),
        ));
    }
}
```

Since every symbol is white in its vertices, its materials decide its color: ink, and
red while the station is down. A status change rewrites a few material colors, the cost
Chapter 8 measured as nothing measurable:

```rust
/// A symbol is drawn in ink, and in red while its station is down: a
/// change of material color, nothing tessellated. Also when the symbol's
/// meshes appear, since their materials are new.
fn tint_symbols(
    stations: Query<(Ref<Status>, &Children)>,
    symbols: Query<Ref<SymbolSpawned>>,
    meshes: Query<&SymbolMesh>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for (status, children) in &stations {
        for child in children {
            let Ok(spawned) = symbols.get(*child) else {
                continue;
            };
            if !(status.is_changed() || spawned.is_changed()) {
                continue;
            }
            let color = if *status == Status::Down { ALARM } else { INK };
            for part in
                std::iter::once(spawned.body).chain(spawned.parts.iter().copied())
            {
                if let Ok(mesh) = meshes.get(part)
                    && let Some(mut material) = materials.get_mut(&mesh.material)
                {
                    material.color = color;
                }
            }
        }
    }
}
```

The station's body already shows the status in its fill, so the red symbol is a second,
redundant cue, which is good practice for a drawing that some readers see without color.

### Parts that move

The plan for this chapter animated symbols with Lottie files, animations exported from
design tools, which `bevy_vello` plays through `velato` (its `lottie` feature, which this
chapter leaves off). A mesh-based symbol has a
simpler mechanism, and in a twin a better one: a part is an entity centered on its
pivot, so turning it is a rotation of its transform, driven by the model:

```rust
/// The saw's blade and the washer's fan turn while their station runs. A
/// part is an entity centered on its pivot, so turning it is a rotation of
/// its transform.
fn turn_parts(
    time: Res<Time>,
    stations: Query<(&Status, &Children)>,
    symbols: Query<&SymbolSpawned>,
    mut parts: Query<(&SymbolMesh, &mut Transform)>,
) {
    for (status, children) in &stations {
        if *status != Status::Running {
            continue;
        }
        for spawned in children.iter().filter_map(|c| symbols.get(c).ok()) {
            for &part in &spawned.parts {
                if let Ok((mesh, mut transform)) = parts.get_mut(part)
                    && matches!(mesh.part.as_str(), "blade" | "fan")
                {
                    transform.rotate_z(-3.0 * time.delta_secs());
                }
            }
        }
    }
}
```

The saw's blade and the washer's fan turn while their station runs and stop when it
does not. That is less than an animation tool can do: no easing curves designed by
someone else, no shapes morphing into others. For a process display it is usually what
you want. Motion draws the eye, so it should say something about the process, and here
it says exactly one thing.

### Picking

A symbol is meshes, so Bevy's mesh picking sees it, triangle by triangle: a click
between the saw's teeth misses, a click on a tooth hits. The meshes are children of the
symbol's entity, itself a child of the station, so the click bubbles up to the station,
and Chapter 8's observer selects it. `bevy_vello`'s picking, by comparison, tests an
entity's bounding box, which for a ring or a diagonal line covers mostly empty space.
Decoration that should never take a hit, labels and dimension lines here, gets
`Pickable::IGNORE`.

### Layers

Symbols, conveyors, stations and labels are all meshes whose material blends, so they
are all drawn in Bevy's transparent 2D phase and sorted by their `z` (Chapter 8). The
annotated line puts each symbol 0.3 above its station's body, in front of the station's
frame (0.1) and name (0.2), and a part goes 0.001 above its symbol's body. There is no layer of its
own to fit in between, which is the question a vector renderer raises (the section on
Vello shows its answer).

## Text that stays sharp

A schematic is full of text: names, values with units, dimension labels, notes. Volume
1, Chapter 18 drew labels with `Text2d`, and Chapter 8 named its stations that way. In a
drawing that operators zoom into, `Text2d` has a limit that its documentation does not
make obvious: it rasterizes its glyphs into a font atlas at its font size times the
*render target's* scale factor, the window's, and never looks at the camera's
projection. In Bevy 0.20, `update_text2d_layout` takes the scale factor from
`Camera::target_scaling_factor`. Zoom the camera in four times, and each glyph's pixels
are magnified four times, smoothed by the texture filter into a blur.

`ch09_symbol_sheet` shows it with two cameras on one world. The left view, at a zoom of
1, shows every symbol of the chapter with its name, and a framed cell; the right view
shows the cell four times as large:

```rust
// The right view: the same world, four times as large, around the cell.
// `SharpText` follows its zoom.
let right = commands
    .spawn((
        RightCamera,
        ZoomTarget,
        Camera2d,
        Camera {
            order: 1,
            ..default()
        },
        Msaa::Sample4,
        Projection::Orthographic(OrthographicProjection {
            scale: 0.25,
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_translation(CELL.extend(0.0)),
    ))
    .id();
```

```sh
cargo run -p ch09-symbols --example ch09_symbol_sheet
```

![Left, at a zoom of 1: the six symbols as meshes, each named in outline text, and the tank once more as resvg draws it, with its metal gradient, its blue level gauge and a soft shadow; the tessellated tank beside it is flat gray. Below, the framed cell. Right, the cell four times as large: the saw as a mesh is crisp, the same saw as a 64-pixel image is blurred; of the three labels "Mill 87.5 %", the first, Text2d, is blurred, the second, Text2d rasterized for the zoom, and the third, outlines, are sharp.](../images/screens/ch09_symbol_sheet.png)

The cell holds the saw twice, as a mesh and as an image of 64 pixels, and one label three
ways. The first is plain `Text2d`, blurred at four times its size. The other two are
the two remedies.

### Rasterize again for the zoom

The first remedy keeps `Text2d` and asks it for more pixels. If a label's font size is
multiplied by the zoom and its transform scaled down by the same factor, it covers the
same part of the world, and Bevy rasterizes its glyphs at the size they appear:

```rust
/// A `Text2d` label in world space whose glyphs are rasterized again for
/// the zoom level: its font size is `size` times the level, and its
/// transform's scale the inverse, so it covers the same part of the world.
#[derive(Component, Clone, Copy, Debug)]
#[require(Text2d)]
pub struct SharpText {
    /// The font size in world units.
    pub size: f32,
}

/// The camera whose zoom `SharpText` follows.
#[derive(Component, Default)]
pub struct ZoomTarget;

/// The current level, a power of two between 1 and `max`: the smallest
/// that is at least the camera's zoom.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct ZoomLevel {
    pub level: f32,
    pub max: f32,
}

impl Default for ZoomLevel {
    fn default() -> Self {
        Self {
            level: 1.0,
            max: 8.0,
        }
    }
}

fn follow_zoom(
    camera: Option<Single<&Projection, With<ZoomTarget>>>,
    mut zoom: ResMut<ZoomLevel>,
) {
    let Some(camera) = camera else { return };
    let Projection::Orthographic(ortho) = *camera else {
        return;
    };
    // An orthographic scale of 0.25 shows the world four times as large.
    let magnification = 1.0 / ortho.scale;
    let level = magnification.log2().ceil().exp2().clamp(1.0, zoom.max);
    if zoom.level != level {
        zoom.level = level;
    }
}

fn sharpen(
    zoom: Res<ZoomLevel>,
    mut labels: Query<(Ref<SharpText>, &mut TextFont, &mut Transform)>,
) {
    for (label, mut font, mut transform) in &mut labels {
        if !(zoom.is_changed() || label.is_added()) {
            continue;
        }
        // Writing the font starts a new layout: only when it changes.
        let wanted = FontSize::Px(label.size * zoom.level);
        if font.font_size != wanted {
            font.font_size = wanted;
        }
        transform.scale = Vec3::new(1.0 / zoom.level, 1.0 / zoom.level, 1.0);
    }
}
```

The zoom is rounded up to a power of two, 1, 2, 4 or 8, for a reason in Bevy's font
atlas: glyphs are cached by font, size and a few other properties (`FontAtlasKey`), so
every distinct size gets its own atlas, and a label whose size followed the zoom
continuously would fill memory with sizes used for one frame. With four levels, each
glyph is rasterized at most four times. Every level change also lays out every such
label again, so a drawing with thousands of labels pays a noticeable frame when the zoom
crosses a power of two. Below a level's zoom the glyphs are a little larger than their
pixels, which the texture filter handles well.

### Draw the glyphs as outlines

The second remedy treats a label like a symbol: lay the text out, turn the glyphs into
paths, tessellate the paths. usvg does the first two steps for SVG text, with shaping
(kerning, ligatures, any script the font covers), so a label becomes a one-line SVG
document:

```rust
/// A label drawn as glyph outlines, rebuilt whenever it changes.
#[derive(Component, Clone, Debug)]
#[require(Mesh2d, Transform, Visibility)]
pub struct OutlineText {
    pub text: String,
    /// The font size, in world units.
    pub size: f32,
    /// Horizontal anchor: -0.5 puts the text's left edge at the entity,
    /// 0 its middle, 0.5 its right edge. Capitals are centered vertically.
    pub anchor: f32,
    /// The color of the label's material, which tints its white outlines.
    pub color: Color,
}

impl OutlineText {
    pub fn new(text: impl Into<String>, size: f32) -> Self {
        Self {
            text: text.into(),
            size,
            anchor: 0.0,
            color: Color::srgb(0.12, 0.14, 0.16),
        }
    }

    pub fn anchored(mut self, anchor: f32) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn colored(mut self, color: Color) -> Self {
        self.color = color;
        self
    }
}

/// A one-line SVG document with the text, for usvg to lay out.
fn label_document(text: &str, size: f32) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">
        <text x="1" y="1" font-family="{FONT_FAMILY}" font-size="{size}">{escaped}</text>
        </svg>"#
    )
}

/// The label's outlines as a white mesh: usvg shapes the text (kerning,
/// ligatures, any script the font covers) and converts the glyphs to paths,
/// and the symbol loader's tessellation fills them.
pub fn outline_mesh(
    label: &OutlineText,
    fonts: &dyn usvg::FontResolver,
) -> Option<Mesh> {
    let tree =
        svg::parse(label_document(&label.text, label.size).as_bytes(), fonts).ok()?;
    let settings = SymbolSettings {
        // A twentieth of a percent of the size: invisible at 8x.
        tolerance: label.size * 0.0005,
        monochrome: true,
    };
    let mut mesh = svg::tessellate(&tree, &settings).body;
    // The baseline is at the document's middle, which the tessellation put
    // at the origin. Move the ink box to the anchor, and the baseline to
    // 0.35 of the size below the origin, which centers Fira Mono's capitals.
    let (min, max) = ink_bounds(&mesh)?;
    let x = -min.x - (max.x - min.x) * (label.anchor + 0.5);
    mesh.translate_by(Vec3::new(x, -0.35 * label.size, 0.0));
    Some(mesh)
}
```

A system builds the mesh whenever the label changes, with a material of the label's
own, white outlines tinted by its color:

```rust
#[allow(clippy::type_complexity)]
fn build_outline_text(
    mut labels: Query<
        (
            Entity,
            &OutlineText,
            &mut Mesh2d,
            Option<&MeshMaterial2d<ColorMaterial>>,
        ),
        Changed<OutlineText>,
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut cost: ResMut<OutlineCost>,
    mut commands: Commands,
) {
    let started = Instant::now();
    let mut count = 0;
    for (entity, label, mut mesh, material) in &mut labels {
        count += 1;
        if let Some(outlines) = outline_mesh(label, &BookFont) {
            mesh.0 = meshes.add(outlines);
        }
        // White outlines; the label's own material gives the color.
        if let Some(material) = material {
            if let Some(mut material) = materials.get_mut(&material.0) {
                material.color = label.color;
            }
        } else {
            let material = materials.add(label.color);
            commands.entity(entity).insert(MeshMaterial2d(material));
        }
    }
    *cost = OutlineCost {
        labels: count,
        ms: started.elapsed().as_secs_f64() * 1e3,
    };
}
```

Part 3 of `ch09_symbol_costs` measures it:

```text
3. Outline labels: layout, outlines and tessellation (median of 50)
    4 characters    143 vertices   0.030 ms   Mill
   20 characters   1028 vertices   0.194 ms   Mill  87.5 %  55.0 s
   39 characters   2171 vertices   0.675 ms   Nozzle 3 replaced on 11 November, 60 °C
```

About 50 vertices per character, and 8 to 17 µs, more per character in longer lines. A dimension
label that never changes costs that once. A value that changes every second costs it
every second, which is fine for dozens of values and not for thousands; Chapter 8's rule
about geometry that changes every frame applies to text as geometry too.

### Which to use

At the size it was set for, a label looks the same all three ways: in the figure's left
view, the cell's labels are hard to tell apart. Outlines are not hinted and their edges
are antialiased by the camera's multisampling, four samples per pixel, rather than by
the rasterizer's exact coverage, so at the smallest sizes Bevy's own glyphs have the
edge in principle. Under zoom the choice is clear:

- **`Text2d`** for labels at a fixed size on the screen, or in a view that does not zoom.
  Panels, keys and the legend below are Bevy UI, which has the same property.
- **`SharpText`** for many labels in a zoomable view whose text changes often: values
  that update every second. The text stays Bevy's, with its layout and its atlas.
- **`OutlineText`** for labels that belong to the drawing: names, dimensions, notes.
  They zoom without limit, rotate with the drawing, sort and pick like the rest of it,
  and cost a few microseconds per character when they change.

Vello's `VelloText2d` is a fourth way, sharp at any zoom like outlines and laid out
again in every frame; the section on Vello shows it and measures it.

## When a mesh is not enough: resvg

The tank in the figure is the case tessellation cannot handle: a metal gradient across
the vessel, a gradient in the level gauge, and a soft shadow beneath. The loader draws it
flat and gray and says so. For drawings like that, an illustration, a logo, a photo-like
icon, a rasterizer is the right tool. resvg renders the very tree usvg parsed, with every
feature, into a tiny-skia pixmap:

```rust
/// Renders a document at `scale` pixels per unit into an sRGB image with
/// straight alpha, as Bevy's sprites expect. tiny-skia, resvg's canvas,
/// keeps premultiplied alpha, so every pixel is converted.
pub fn rasterize(tree: &usvg::Tree, scale: f32) -> Option<Image> {
    let size = tree.size().to_int_size().scale_by(scale)?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size.width(), size.height())?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    let data = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let c = pixel.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(Image::new(
        Extent3d {
            width: size.width(),
            height: size.height(),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ))
}
```

A `RasterSymbol` component shows a symbol as a sprite of its image, at a chosen number of
pixels per unit, rasterized again when that changes:

```rust
/// A symbol shown as a sprite of its rasterized image, `pixels_per_unit`
/// pixels for each of the drawing's units; rasterized again when that
/// changes.
#[derive(Component, Clone, Debug)]
#[require(Sprite)]
pub struct RasterSymbol {
    pub symbol: Handle<VectorSymbol>,
    pub pixels_per_unit: f32,
}

/// The last rasterization: how many symbols, how long, and how many bytes
/// their images hold.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct RasterCost {
    pub symbols: usize,
    pub ms: f64,
    pub bytes: usize,
}

fn rasterize_symbols(
    mut symbols: Query<(Ref<RasterSymbol>, &mut Sprite)>,
    vectors: Res<Assets<VectorSymbol>>,
    mut images: ResMut<Assets<Image>>,
    mut cost: ResMut<RasterCost>,
) {
    let started = Instant::now();
    let mut done = RasterCost::default();
    for (raster, mut sprite) in &mut symbols {
        // Until the symbol has loaded, the sprite has no image.
        let fresh = sprite.image == Handle::default();
        if !(raster.is_changed() || fresh) {
            continue;
        }
        let Some(vector) = vectors.get(&raster.symbol) else {
            continue;
        };
        let Some(image) = rasterize(&vector.tree, raster.pixels_per_unit) else {
            continue;
        };
        done.symbols += 1;
        done.bytes += image.data.as_ref().map_or(0, Vec::len);
        sprite.image = images.add(image);
        sprite.custom_size = Some(vector.size);
    }
    if done.symbols > 0 {
        done.ms = started.elapsed().as_secs_f64() * 1e3;
        *cost = done;
    }
}
```

Part 2 of `ch09_symbol_costs` shows what images cost:

```text
2. Rasterize with resvg (median of 20)
   symbol    64 px            256 px           1024 px
   saw        0.10 ms    16 KiB    0.42 ms   256 KiB    2.99 ms  4096 KiB
   mill       0.04 ms    16 KiB    0.20 ms   256 KiB    2.29 ms  4096 KiB
   ...
   tank       0.10 ms    16 KiB    0.70 ms   256 KiB    8.77 ms  4096 KiB
```

Time and memory grow with the square of the size. At 64 pixels a symbol takes a twentieth
to a tenth of a millisecond and 16 KiB; at 1024 pixels, enough for a 64-unit symbol at a
zoom of 16, it is 4 MiB each, and the tank, with its blur, takes 9 ms, more than half a
frame. With resvg 0.50 it took 34 ms there, two frames: 0.51 hands filters to a new
crate, filtra, which runs them with the processor's SIMD instructions (NEON on this
Mac), and draws the other symbols in the same time as before. Rasterizing again at every
zoom step, as `SharpText` does, works for a few images; the [R] key of the symbol sheet
does it for the cell's saw, which comes out as sharp as the mesh. For a drawing of
hundreds of symbols, keep rasterized images for what needs them and tessellate the rest.
Vello, at the end of the chapter, draws the tank's gradients at any zoom, but not its
shadow.

## Annotations

Annotations are what a technical drawing adds to the picture: dimensions, notes, a
legend, a scale. Two kinds of space are involved, as in Volume 1, Chapter 18. A dimension
or a note belongs to the drawing: it pans and zooms with it, so it is lyon shapes and
outline text in world space. A legend or a scale bar belongs to the window: it stays in a
corner at a fixed size, so it is Bevy UI.

### Dimension lines

A dimension in a technical drawing has a recognizable form: two extension lines that
start a little off the measured element and run a little past the dimension line, the
dimension line itself with an arrowhead at each end, and the value above its middle,
readable from below or from the right:

```rust
/// The distance between two points of the drawing, drawn as in a technical
/// drawing: extension lines from the points, a dimension line `offset`
/// beside them with an arrowhead at each end, and the value above it.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct Dimension {
    pub from: Vec2,
    pub to: Vec2,
    /// How far beside the points the dimension line runs, to the left of
    /// the direction from `from` to `to`.
    pub offset: f32,
    pub label: String,
}

/// An arrowhead with its tip at `tip`, pointing along `direction`.
fn arrowhead(tip: Vec2, direction: Vec2) -> shapes::Polygon {
    let along = direction.normalize_or(Vec2::X);
    let across = along.perp() * 3.0;
    let base = tip - along * 10.0;
    shapes::Polygon {
        points: vec![tip, base + across, base - across],
        closed: true,
    }
}

fn line(points: Vec<Vec2>) -> shapes::Polygon {
    shapes::Polygon {
        points,
        closed: false,
    }
}

fn draw_dimensions(
    dimensions: Query<(Entity, &Dimension), Changed<Dimension>>,
    mut commands: Commands,
) {
    for (entity, dimension) in &dimensions {
        let (a, b) = (dimension.from, dimension.to);
        let along = (b - a).normalize_or(Vec2::X);
        let side = along.perp();
        let (a_line, b_line) =
            (a + side * dimension.offset, b + side * dimension.offset);
        // Extension lines start a little off the element and end a little
        // past the dimension line, as drawing standards ask.
        let gap = side * 4.0 * dimension.offset.signum();
        let past = side * 5.0 * dimension.offset.signum();
        let thin = ShapeBuilder::with(&line(vec![a + gap, a_line + past]))
            .add(&line(vec![b + gap, b_line + past]))
            .add(&line(vec![a_line, b_line]))
            .stroke((ANNOTATION, 1.0))
            .build();
        let heads = ShapeBuilder::with(&arrowhead(a_line, a_line - b_line))
            .add(&arrowhead(b_line, b_line - a_line))
            .fill(ANNOTATION)
            .build();
        // The value stands above the line's middle and reads from below or
        // from the right, never upside down.
        let mut angle = along.to_angle();
        if angle > FRAC_PI_2 || angle <= -FRAC_PI_2 {
            angle += PI;
        }
        let label_at = (a_line + b_line) / 2.0 + Vec2::from_angle(angle).perp() * 9.0;
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|parts| {
                parts.spawn((thin, Pickable::IGNORE));
                parts.spawn((heads, Pickable::IGNORE));
                parts.spawn((
                    OutlineText::new(dimension.label.clone(), 11.0).colored(ANNOTATION),
                    Transform::from_translation(label_at.extend(0.01))
                        .with_rotation(Quat::from_rotation_z(angle)),
                    Pickable::IGNORE,
                ));
            });
    }
}
```

The shapes are combined with `ShapeBuilder::add`, as Chapter 8 combined its geometry:
one entity for the thin lines, one for the arrowheads, and the label. A dimension that
changes, because its stations moved, despawns its children and draws them again.

### Leaders

A leader points from a note to what it is about: a dot on the element, a line, a short
horizontal shoulder, and the note's text beside it, on the side away from the element:

```rust
/// A note pointing at something: a dot on it, a line to the note, a short
/// horizontal shoulder, and the note's text beside the shoulder.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct Leader {
    /// The point the note is about.
    pub at: Vec2,
    /// Where the line ends and the shoulder begins.
    pub bend: Vec2,
    pub note: String,
}

fn draw_leaders(
    leaders: Query<(Entity, &Leader), Changed<Leader>>,
    mut commands: Commands,
) {
    for (entity, leader) in &leaders {
        // The shoulder points away from the annotated point.
        let toward = if leader.bend.x >= leader.at.x {
            1.0
        } else {
            -1.0
        };
        let shoulder = leader.bend + Vec2::new(14.0 * toward, 0.0);
        let path = ShapeBuilder::with(&line(vec![leader.at, leader.bend, shoulder]))
            .stroke((ANNOTATION, 1.0))
            .build();
        let dot = ShapeBuilder::with(&shapes::Circle {
            radius: 2.5,
            center: leader.at,
        })
        .fill(ANNOTATION)
        .build();
        let text_at = shoulder + Vec2::new(4.0 * toward, 0.0);
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|parts| {
                parts.spawn((path, Pickable::IGNORE));
                parts.spawn((dot, Pickable::IGNORE));
                parts.spawn((
                    OutlineText::new(leader.note.clone(), 11.0)
                        .anchored(-0.5 * toward)
                        .colored(ANNOTATION),
                    Transform::from_translation(text_at.extend(0.01)),
                    Pickable::IGNORE,
                ));
            });
    }
}
```

The annotated line spawns its annotations from data: dimensions between neighboring
stations, from the tops of their symbols, and the whole line above; notes on a light
barrier and on the rework loop:

```rust
fn spawn_annotations(mut commands: Commands) {
    let xs = [-500.0, -250.0, 0.0, 250.0, 500.0];
    // Between neighbors, from the tops of the symbols, which stand on the
    // stations' center lines; and the whole line once more above.
    for pair in xs.windows(2) {
        let meters = (pair[1] - pair[0]) / UNITS_PER_METER;
        commands.spawn(Dimension {
            from: Vec2::new(pair[0], 180.0),
            to: Vec2::new(pair[1], 180.0),
            offset: 16.0,
            label: format!("{meters:.2} m"),
        });
    }
    commands.spawn(Dimension {
        from: Vec2::new(xs[0], 180.0),
        to: Vec2::new(xs[4], 180.0),
        offset: 48.0,
        label: format!("{:.2} m", (xs[4] - xs[0]) / UNITS_PER_METER),
    });
    // Notes on the light barrier before the Wash, and on the rework loop.
    commands.spawn(Leader {
        at: Vec2::new(145.0, 53.0),
        bend: Vec2::new(105.0, -25.0),
        note: "B3 cleaned on 11 Nov".into(),
    });
    commands.spawn(Leader {
        at: Vec2::new(-60.0, -120.0),
        bend: Vec2::new(-120.0, -170.0),
        note: "rework, back to the Mill: 8 places".into(),
    });
}
```

### Keys in screen space

The legend is a column of swatches and names in a bordered box, built from a list:

```rust
/// A legend in a corner of the window: a swatch and a name for each entry,
/// in Bevy UI, so it neither pans nor zooms.
pub fn legend(title: &str, entries: &[(Color, &str)], font: TextFont) -> impl Bundle {
    let rows: Vec<_> = entries
        .iter()
        .map(|(color, name)| {
            (
                Node {
                    column_gap: px(8),
                    align_items: AlignItems::Center,
                    ..default()
                },
                children![
                    (
                        Node {
                            width: px(14),
                            height: px(14),
                            ..default()
                        },
                        BackgroundColor(*color),
                        BorderColor::all(Color::srgb(0.16, 0.18, 0.21)),
                    ),
                    (Text::new(*name), font.clone(), TextColor(LEGEND_INK)),
                ],
            )
        })
        .collect();
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            padding: UiRect::all(px(8)),
            border: UiRect::all(px(1)),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
        BorderColor::all(Color::srgb(0.6, 0.62, 0.65)),
        Children::spawn((
            Spawn((Text::new(title), font.clone(), TextColor(LEGEND_INK))),
            SpawnIter(rows.into_iter()),
        )),
    )
}

const LEGEND_INK: Color = Color::srgb(0.16, 0.18, 0.21);
```

A scale bar is the one key that must know the camera: its width in pixels is its length
in world units divided by the projection's scale, the world units per logical pixel:

```rust
/// A scale bar in Bevy UI whose length follows the camera's zoom: `meters`
/// long at `units_per_meter` world units to the meter.
#[derive(Component, Clone, Copy, Debug)]
pub struct ScaleBar {
    pub meters: f32,
    pub units_per_meter: f32,
}

fn fit_scale_bars(
    camera: Single<&Projection, With<Camera2d>>,
    mut bars: Query<(&ScaleBar, &mut Node)>,
) {
    let Projection::Orthographic(ortho) = *camera else {
        return;
    };
    for (bar, mut node) in &mut bars {
        // World units per logical pixel is the projection's scale.
        let width = px(bar.meters * bar.units_per_meter / ortho.scale);
        if node.width != width {
            node.width = width;
        }
    }
}
```

The annotated line puts both in the window's lower corners:

```rust
fn spawn_ui(asset_server: Res<AssetServer>, mut commands: Commands) {
    let font = TextFont {
        font: FontSource::Handle(asset_server.load("fonts/FiraMono-Medium.ttf")),
        font_size: FontSize::Px(14.0),
        ..default()
    };
    let entries = [
        (status_color(Status::Running), "running"),
        (status_color(Status::Idle), "idle"),
        (status_color(Status::Blocked), "blocked"),
        (status_color(Status::Down), "down"),
    ];
    commands.spawn(legend("Status", &entries, font.clone()));
    // The scale bar: a 2-meter bar whose width follows the zoom.
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            right: px(16),
            bottom: px(14),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            (Text::new("2 m"), font.clone(), TextColor(INK)),
            (
                ScaleBar {
                    meters: 2.0,
                    units_per_meter: UNITS_PER_METER,
                },
                Node {
                    height: px(6),
                    border: UiRect::all(px(1)),
                    ..default()
                },
                BackgroundColor(INK),
                BorderColor::all(INK),
            ),
        ],
    ));
```

## Putting it together: the annotated line

```sh
cargo run -p ch09-symbols --example ch09_annotated_line
cargo run -p ch09-symbols --example ch09_annotated_line -- --demo
```

The program adds Chapter 8's line and schematic, lyon's plugin, mesh picking and the
chapter's plugins, and a camera that zooms with the wheel and pans with the right
button. With `--demo`, the mouse's own pointer clicks the Wash's symbol, on the left wall
of its basin, as Chapter 8's demo clicked its body.

![The line of Chapter 8 with a symbol above every station: a saw, a mill, a drill, a washer and an inspection lens with QC. The Wash is down, so its body is red and its symbol is drawn in red; it is selected, with a thick blue frame, by the demo's click on its symbol. Dimension lines in blue run above the symbols, 5.00 m between neighbors and 20.00 m over the whole line. Leaders point at the light barrier before the Wash ("B3 cleaned on 11 Nov") and at the rework loop. A legend of the four status colors sits in the lower left corner, a 2 m scale bar in the lower right.](../images/screens/ch09_annotated_line.png)

The click landed on a mesh of the washer's symbol, bubbled up through the symbol's
entity to the station, and selected it: the panel names the Wash. The Wash is down, so
its symbol is red; the Saw runs, and its blade has turned since the start, which the
still image can only show as teeth at a different angle from the sheet's. Seven outline
labels were built when the annotations appeared, in about 1.4 ms together, and none since:
nothing in the annotations changes.

Zoom in with the wheel. Everything in the drawing stays sharp, the symbols, the
dimension labels and the notes, while the stations' names, which are Chapter 8's
`Text2d`, blur. The scale bar grows with the zoom and the legend does not.

## The twin, version 2

The twin's schematic, `twin2-schematic`, is the piece Chapters 8 and 9 planned together:
Chapter 8's shapes for the line and this chapter's symbols and annotations, in a tab of
the workbench. It was built on 12 November, the day this chapter stopped waiting for
Vello, behind a cargo feature, `schematic`, which the engineering tool leaves off by
default, as it does the particles and the outlines, so that Chapter 16's measured build
is unchanged:

```sh
cargo run -p twin2-schematic --example twin2_schematic -- --demo
cargo run -p twin2-studio --features schematic
```

The first command, from `volume-3/code/twin/`, runs the twin with nothing but the
schematic; the second, the engineering tool with it in a tab. The crate copies this
chapter's loader, as the twin's workspace copies Chapter 7's: without the parsed tree,
since the twin rasterizes nothing, and with one addition, since render layers are not
inherited: a symbol's meshes take their symbol's layers and pickability.

### Drawings beside the model

Chapter 8 put each shape on the model's own entity, so that the shape *was* the
station. In the twin that cannot work. Volume 2's view gives every station a transform
at its footprint in the hall, and every belt and part meshes and transforms of their
own in 3D, and an entity has one transform. So each drawing is an entity of its own,
one relationship away from what it stands for:

```rust
/// A drawing of the schematic, and the model entity it stands for: one
/// relationship away, since the model entity's transform is the 3D view's.
#[derive(Component, Debug)]
#[relationship(relationship_target = Drawings)]
pub struct DrawingOf(pub Entity);

/// On a station or a belt: its drawings, kept by Bevy, and despawned with
/// it (`linked_spawn`).
#[derive(Component, Debug)]
#[relationship_target(relationship = DrawingOf, linked_spawn)]
pub struct Drawings(Vec<Entity>);

impl Drawings {
    pub fn entities(&self) -> &[Entity] {
        &self.0
    }
}
```

Systems draw every station and belt that has no `Drawings` yet, at 40 units to the meter
of the line's layout: the hall's x is the drawing's x, and its z, across the hall, is
the drawing's y, downward. The relationship keeps what Chapter 8 wanted from shapes on
the model: a drawing despawns with its station (`linked_spawn`), the systems that recolor
and rebuild read the model through `DrawingOf`, and a click maps back to the station in
one step:

```rust
/// A click on a station's drawing, its symbol included, selects that
/// station alone, for every view: the `Selected` marker that Chapter 10's
/// highlight reads, and Volume 2's `SelectedStation`. The click stops
/// here; a click on the background reaches the window, which clears.
fn click_station(
    mut click: On<PointerClick>,
    drawings: Query<&DrawingOf, With<StationDrawing>>,
    marked: Query<Entity, With<Selected>>,
    mut primary: ResMut<SelectedStation>,
    mut commands: Commands,
) {
    let Ok(of) = drawings.get(click.entity) else {
        return;
    };
    click.propagate(false);
    if click.button != PointerButton::Primary {
        return;
    }
    for entity in &marked {
        if entity != of.0 {
            commands.entity(entity).remove::<Selected>();
        }
    }
    commands.entity(of.0).insert(Selected);
    primary.0 = Some(of.0);
}
```

The click sets Chapter 10's `Selected` marker and Volume 2's `SelectedStation`, so the
scene, the station table and the inspector follow, and a selection made in any of them
thickens the station's frame in the schematic. Recoloring is Chapter 8's: a status
change writes the body's material, and a test checks that nothing is tessellated and that
a breakdown turns the symbol red through its materials too.

### Symbols from the view configuration

The view configuration of Chapter 7 names a model file per station type; it now names a
symbol file per type too:

```toml
# A symbol per station type for the schematic (Volume 3, Chapter 9), drawn
# for the book as line art in one ink: the schematic loads them monochrome
# and colors each with a material of its own. Paths are relative to this
# file. A group whose id starts with `part-` turns while its station works:
# the saw's blade and the washer's fan.
[symbols]
saw = "../symbols/saw.svg"
mill = "../symbols/mill.svg"
drill = "../symbols/drill.svg"
wash = "../symbols/wash.svg"
inspect = "../symbols/inspect.svg"
```

A new symbol is a change of data, hot reloaded like the models. The symbols load
monochrome, are inked or red as in the annotated line, and their parts turn at half a
turn per second of wall-clock time while their station works, whatever the twin's speed:
at 60 times real time, a turning blade at the simulation's pace would only flicker.

### Annotations

Each station shows its name and its utilization, "67.3 % busy", as outline labels; the
utilization is formatted at most once a second of wall-clock time and rebuilt only when
its text changes, which keeps the twin's labels within the cost the chapter measured.
Each belt gets a dimension between the centers of its stations, "7.00 m" on line 1, from
the layout. The program `twin2_schematic` adds a legend of the status colors in Bevy UI;
in the workbench, the station table says the same in words.

### One more camera in the window

The schematic has its own render layer, 3, and its own 2D camera, drawn after the 3D
view and before the workbench's egui. Fitting it to the tab is Chapter 2's
`fit_scene_camera` again, for a `SchematicTab`. Two cameras with viewports in one window
held a surprise. They share the window's textures, and only the first camera of a frame
clears them, all of them, whatever its viewport. And a camera with a viewport that
renders second gets no multisample writeback by default (`MsaaWriteback::Auto` writes
back only for a full-window camera), so its multisampled pass replaced what the 3D view
had drawn. The symbol sheet's two 2D cameras showed nothing of the kind; a 2D camera
after a 3D one did. The schematic's camera therefore writes back always, clears to
transparent, and draws its own sheet of paper:

```rust
/// The schematic's camera.
#[derive(Component, Debug)]
pub struct TwinSchematicCamera;

/// Until the user pans or zooms, the view fits the whole line, and fits it
/// again when its viewport changes size.
#[derive(Resource, Debug, Default)]
pub struct SchematicView {
    pub moved: bool,
    fitted: Option<(Vec2, Rect)>,
}

fn spawn_camera(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.spawn((
        Name::new("Schematic camera"),
        TwinSchematicCamera,
        Camera2d,
        Camera {
            // After the 3D view (0), before the workbench's egui (2).
            order: 1,
            // Keep what the 3D camera drew in the shared texture.
            msaa_writeback: MsaaWriteback::Always,
            // Where it clears first, the workbench's egui draws the
            // texture over the window: transparent outside the paper.
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        Msaa::Sample4,
        on_schematic(),
        // Mesh picking casts rays only from cameras with this marker.
        MeshPickingCamera,
    ));
    // The paper: far larger than any view the zoom allows, below the rest.
    commands.spawn((
        Name::new("Schematic sheet"),
        Mesh2d(meshes.add(Rectangle::new(200_000.0, 200_000.0))),
        MeshMaterial2d(materials.add(PAPER)),
        Transform::from_xyz(0.0, 0.0, -10.0),
        on_schematic(),
    ));
}
```

The twin picks stations in 3D by their colliders (Chapter 10), and mesh picking would make
every 3D mesh pickable a second time. The schematic's plugin therefore restricts mesh
picking to what carries a marker, its camera and its shapes:

```rust
/// The drawing with its camera, input and picking. Mesh picking sees only
/// what carries a marker: the schematic's camera and shapes, not the 3D
/// view's meshes, which the twin picks by their colliders (Chapter 10).
pub struct SchematicPlugin;

impl Plugin for SchematicPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<MeshPickingPlugin>() {
            app.add_plugins(MeshPickingPlugin);
        }
        app.insert_resource(MeshPickingSettings {
            require_markers: true,
            ..default()
        })
        .init_resource::<PointerGate>()
        .add_plugins((SchematicDrawingPlugin, camera::SchematicCameraPlugin));
    }
}
```

![The twin's schematic of line 1 at 03:30 of simulated time, at ten times real time: five stations seven meters apart, with dimension lines along the top. The Saw is blocked, ochre, with all four places of its belt filled; the Mill is down, its body and its symbol red; the Drill and the Wash work, green; Inspect is starved, gray. Each station shows its utilization below, from 51.1 % at Inspect to 92.1 % at the Mill. The Wash is selected by the demo's click, with a thick blue frame, and a legend of the status colors stands in the lower left corner.](../images/screens/ch09_twin_schematic.png)

Five tests, on line 1 loaded as Volume 2 loads it, pin the piece down: every station and
belt is drawn, with only the blade and the fan as parts; a status change recolors without
a new mesh; a change of a belt's load rebuilds only its slots, and only when the count
changes; every station type of the view configuration has a symbol that loads with no
approximation; and a click on a symbol selects its station.

## Vello beside the meshes

`bevy_vello` is the integration of Vello with Bevy, from the Linebender project, which
maintains Vello, usvg and resvg too. Its release for Bevy 0.20, 0.15.0, came on
7 December 2026, with Vello 0.12. The chapter adds it to its crate with two features,
`svg` for files and `text` for labels, and leaves `lottie` and `picking` off:

```toml
# Vello, the GPU vector renderer, through its Bevy integration: 0.15 is the
# release line for Bevy 0.20. `svg` brings `vello_svg`, with a usvg of its
# own (0.48); `text` brings parley, which lays labels out.
bevy_vello = { version = "0.15.0", features = ["svg", "text"] }
```

On Linux, the `text` feature finds system fonts through fontconfig, which the build
links: install `libfontconfig1-dev` (Debian, Ubuntu) or `fontconfig-devel` (Fedora)
first. macOS and Windows need nothing.

`VelloPlugin` renders, and a camera shows Vello's drawings if it carries `VelloView`. The
drawings are components on entities with a transform, like Bevy's own:

- **`VelloScene2d`** holds a Vello scene, built by a system with kurbo shapes and peniko
  brushes, which the crate re-exports. `UiVelloScene` holds one inside a UI node.
- **`VelloSvg2d`** shows a `VelloSvg` asset, an SVG file encoded once as a scene by
  `vello_svg`, centered on its entity, and given a bounding box.
- **`VelloText2d`** lays out a text with parley, in a `VelloFont`, and draws the glyphs
  as outlines.
- **`VelloLottie2d`**, with `lottie`, plays a Lottie animation through `velato`.
- With `picking`, a pointer hits an entity's axis-aligned bounding box.

Vello renders all of them every frame at the size they cover: no tessellation tolerance,
no atlas, gradients included. The rest of this section draws the chapter's symbols and
labels with it, and shows what that keeps, what it loses, where the drawings stand among
the meshes, and what a frame costs.

### Three loaders for one file

The chapter's mesh loader reads `.svg` files, and so does `bevy_vello`'s, and so does a
third, below. Bevy
chooses among loaders of one extension by the asset type the handle asks for, so
`asset_server.load::<VectorSymbol>` and `asset_server.load::<VelloSvg>` on one file give
two assets, one per loader. Two loaders of the *same* asset type for one extension would
conflict, and need a `.meta` file per asset to choose.

`bevy_vello`'s loader parses with `usvg::Options::default()`, whose font database is
empty. The inspection symbol's letters "QC" then have no font, and they vanish, with a
warning in the log ("No match for 'Fira Mono'"). The chapter therefore loads symbols for
Vello as an asset of its own, parsed with the book's font, as the mesh loader parses:

```rust
/// A symbol for Vello: the parsed document, which a scene is encoded from
/// for each ink, and what Vello will leave out.
#[derive(Asset, TypePath)]
pub struct VelloSymbol {
    /// The drawing's size, in its own units: one unit is one world unit.
    pub size: Vec2,
    pub tree: usvg::Tree,
    /// Features Vello does not draw, one line each.
    pub omissions: Vec<String>,
}

impl VelloSymbol {
    /// Parses an SVG document with the given fonts, as the mesh loader's
    /// `parse` does, with `vello_svg`'s usvg.
    pub fn from_data(
        bytes: &[u8],
        fonts: Arc<usvg::fontdb::Database>,
    ) -> Result<VelloSymbol, usvg::Error> {
        let options = usvg::Options {
            fontdb: fonts,
            font_family: FONT_FAMILY.into(),
            ..default()
        };
        let tree = usvg::Tree::from_data(bytes, &options)?;
        let mut omissions = BTreeSet::new();
        find_omissions(tree.root(), &mut omissions);
        Ok(VelloSymbol {
            size: Vec2::new(tree.size().width(), tree.size().height()),
            omissions: omissions.into_iter().map(String::from).collect(),
            tree,
        })
    }
}
```

`vello_svg` 0.12 brings its own usvg, 0.48, beside the chapter's 0.51, and 0.48 takes
its fonts as usvg did up to 0.50, as a fontdb database in its options
(`Options::fontdb`). The chapter's `BookFont` cannot serve it, so the Vello loader gets
the same choice in 0.48's terms, a database with the book's font and nothing else, in
which the generic families `monospace` and `sans-serif` name Fira Mono:

```rust
/// The book's font as `vello_svg`'s usvg takes fonts: a fontdb database with
/// the font and nothing else, which stands for the generic `monospace` and
/// `sans-serif` too, as `BookFont` does for the chapter's usvg.
pub fn book_fontdb() -> Arc<usvg::fontdb::Database> {
    let mut fonts = usvg::fontdb::Database::new();
    fonts.load_font_data(FONT_BYTES.to_vec());
    fonts.set_monospace_family(FONT_FAMILY);
    fonts.set_sans_serif_family(FONT_FAMILY);
    Arc::new(fonts)
}
```

A test checks what the font changes: the inspection symbol has one more path with it,
the outlines of "QC":

```rust
/// `bevy_vello`'s loader parses with an empty font database, as
/// `usvg::Options::default()` has it, and the inspection symbol's letters
/// vanish; with the book's font they are one more path, the span's glyphs
/// as one outline.
#[test]
fn the_book_font_keeps_the_letters_of_a_symbol() {
    let with_font = VelloSymbol::from_data(&bytes("inspect"), book_fontdb()).unwrap();
    let empty = Arc::new(usvg::fontdb::Database::new());
    let without = VelloSymbol::from_data(&bytes("inspect"), empty).unwrap();
    assert_eq!(paths(with_font.tree.root()), paths(without.tree.root()) + 1);
}
```

Vello draws more of SVG than a mesh can, but not everything. `vello_svg` skips filters
and masks without a word, leaves embedded images to its sink, which a scene ignores, and
marks a pattern with a translucent red box. The loader looks for them and reports them,
as the mesh loader reports its approximations:

```rust
/// What `vello_svg` 0.12 does not draw: filters and masks it skips without
/// a word, embedded images it leaves to the sink, which a scene ignores,
/// and patterns it marks with a translucent red box.
fn find_omissions(group: &usvg::Group, notes: &mut BTreeSet<&'static str>) {
    if !group.filters().is_empty() {
        notes.insert("a filter (blur, shadow): left out");
    }
    if group.mask().is_some() {
        notes.insert("a mask: left out");
    }
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => find_omissions(group, notes),
            usvg::Node::Text(text) => find_omissions(text.flattened(), notes),
            usvg::Node::Image(_) => {
                notes.insert("an embedded image: left out");
            }
            usvg::Node::Path(path) => {
                let paints = [
                    path.fill().map(usvg::Fill::paint),
                    path.stroke().map(usvg::Stroke::paint),
                ];
                if paints
                    .into_iter()
                    .flatten()
                    .any(|paint| matches!(paint, usvg::Paint::Pattern(_)))
                {
                    notes.insert("a pattern: drawn as a red box");
                }
            }
        }
    }
}
```

```rust
/// Loads `.svg` files as `VelloSymbol`s. Three loaders now read `.svg`
/// (the mesh loader, `bevy_vello`'s and this one), each for its own asset
/// type, so the type of the handle chooses among them.
#[derive(TypePath)]
pub struct VelloSymbolLoader {
    fonts: Arc<usvg::fontdb::Database>,
}

impl AssetLoader for VelloSymbolLoader {
    type Asset = VelloSymbol;
    type Settings = ();
    type Error = VelloSymbolLoadError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        load_context: &mut LoadContext<'_>,
    ) -> Result<VelloSymbol, VelloSymbolLoadError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let symbol = VelloSymbol::from_data(&bytes, self.fonts.clone())?;
        for note in &symbol.omissions {
            warn!("{} (Vello): {note}", load_context.path());
        }
        Ok(symbol)
    }

    fn extensions(&self) -> &[&str] {
        &["svg"]
    }
}
```

Of the chapter's symbols, only the tank is reported: its gradients Vello draws exactly,
and its shadow, a blur filter, it leaves out.

### One ink, one scene

A Vello scene is a recording of drawing commands, and `vello_svg` writes into anything
that implements its `RenderSink` trait: a scene does, and so can a type of your own. The
chapter's `Inked` sink sits between the two and replaces every paint with one ink,
keeping its opacity, which is what `monochrome` and a material's color do for a mesh:

```rust
/// A sink between `vello_svg` and a scene that draws every fill and stroke
/// in one ink, keeping each paint's opacity: what `monochrome` and a
/// material's color do for a mesh.
struct Inked<'a> {
    scene: &'a mut Scene,
    ink: peniko::Color,
}

/// The ink, as opaque as the paint it replaces; a gradient becomes the
/// ink itself.
pub fn inked(ink: peniko::Color, brush: &Brush) -> Brush {
    let opacity = match brush {
        Brush::Solid(color) => color.components[3],
        _ => 1.0,
    };
    Brush::Solid(ink.multiply_alpha(opacity))
}

impl RenderSink for Inked<'_> {
    fn push_layer(
        &mut self,
        blend: impl Into<BlendMode>,
        alpha: f32,
        transform: Affine,
        shape: &impl Shape,
    ) {
        RenderSink::push_layer(self.scene, blend, alpha, transform, shape);
    }

    fn pop_layer(&mut self) {
        RenderSink::pop_layer(self.scene);
    }

    fn fill(
        &mut self,
        fill: Fill,
        transform: Affine,
        brush: &Brush,
        brush_transform: Affine,
        shape: &impl Shape,
    ) {
        let brush = inked(self.ink, brush);
        RenderSink::fill(self.scene, fill, transform, &brush, brush_transform, shape);
    }

    fn stroke(
        &mut self,
        stroke: &Stroke,
        transform: Affine,
        brush: &Brush,
        brush_transform: Affine,
        shape: &impl Shape,
    ) {
        let brush = inked(self.ink, brush);
        RenderSink::stroke(
            self.scene,
            stroke,
            transform,
            &brush,
            brush_transform,
            shape,
        );
    }
}
```

```rust
/// A symbol's scene, in one ink or in the file's colors, in the drawing's
/// own coordinates: SVG's origin is its top left corner and its y points
/// down, as Vello's does.
pub fn symbol_scene(symbol: &VelloSymbol, ink: Option<Color>) -> Scene {
    let mut scene = Scene::new();
    match ink {
        None => vello_svg::append_tree(&mut scene, &symbol.tree),
        Some(ink) => {
            let mut sink = Inked {
                scene: &mut scene,
                ink: to_peniko(ink),
            };
            vello_svg::append_tree(&mut sink, &symbol.tree);
        }
    }
    scene
}

/// A Bevy color as Vello's, in sRGB.
pub fn to_peniko(color: Color) -> peniko::Color {
    let Srgba {
        red,
        green,
        blue,
        alpha,
    } = color.to_srgba();
    peniko::Color::new([red, green, blue, alpha])
}
```

A scene cannot be tinted after it is encoded, so a red symbol is a scene of its own. The
obvious component for a scene made in code is `VelloScene2d`, one per entity. It is also
the expensive one. `bevy_vello` copies every `VelloScene2d` into the render world in every
frame, and with 5,000 symbols that copy took a frame from 6.2 ms to 10.3 ms. A
`VelloSvg` is an asset, which the render world reaches by its handle. So
`VelloSymbol2d`, the component a symbol entity carries, keeps one `VelloSvg` per symbol
and ink and gives each entity a `VelloSvg2d` with it, as meshes share a material:

```rust
/// A symbol placed in the world for Vello: the entity gets a `VelloSvg2d`
/// with the symbol's scene in its ink once the symbol is loaded, and
/// another when the file or the ink changes.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct VelloSymbol2d {
    pub symbol: Handle<VelloSymbol>,
    /// One color for the whole symbol, or `None` for the file's colors.
    pub ink: Option<Color>,
}

/// One scene per symbol and ink, encoded once and shared by every entity
/// that shows it, as meshes share a material. `bevy_vello` copies a
/// `VelloScene2d` into the render world in every frame, a `VelloSvg` only
/// by its handle.
#[derive(Resource, Default)]
pub struct InkedSymbols(HashMap<InkedSymbol, Handle<VelloSvg>>);

/// A symbol and its ink, as sRGB bytes; `None` for the file's colors.
type InkedSymbol = (AssetId<VelloSymbol>, Option<[u8; 4]>);

fn draw_vello_symbols(
    symbols: Query<(Entity, Ref<VelloSymbol2d>, Has<VelloSvg2d>)>,
    mut events: MessageReader<AssetEvent<VelloSymbol>>,
    assets: Res<Assets<VelloSymbol>>,
    mut scenes: ResMut<Assets<VelloSvg>>,
    mut inked: ResMut<InkedSymbols>,
    mut commands: Commands,
) {
    let modified: Vec<AssetId<VelloSymbol>> = events
        .read()
        .filter_map(|event| match event {
            AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    // A changed file makes every scene made from it stale.
    inked.0.retain(|(id, _), _| !modified.contains(id));
    for (entity, symbol, drawn) in &symbols {
        let stale = symbol.is_changed() || modified.contains(&symbol.symbol.id());
        if drawn && !stale {
            continue;
        }
        let Some(asset) = assets.get(&symbol.symbol) else {
            continue;
        };
        let key: InkedSymbol = (
            symbol.symbol.id(),
            symbol.ink.map(|ink| ink.to_srgba().to_u8_array()),
        );
        let scene = inked.0.entry(key).or_insert_with(|| {
            scenes.add(VelloSvg {
                scene: Arc::new(symbol_scene(asset, symbol.ink)),
                width: asset.size.x,
                height: asset.size.y,
                alpha: 1.0,
            })
        });
        commands.entity(entity).insert(VelloSvg2d(scene.clone()));
    }
}
```

A file that is saved again, with hot reloading, drops every scene made from it, and each
entity gets a new one. A test loads the washer through the asset server and checks the
sharing:

```rust
/// Loaded through the asset server, a symbol gives its entity a scene;
/// entities with the same ink share one, and a new ink gives another.
#[test]
fn symbols_in_one_ink_share_a_scene() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<VelloSvg>()
        .add_plugins(VelloSymbolPlugin);
    let symbol: Handle<VelloSymbol> = app
        .world()
        .resource::<AssetServer>()
        .load("symbols/wash.svg");
    let [a, b] = [(); 2].map(|()| {
        let symbol = symbol.clone();
        app.world_mut()
            .spawn(VelloSymbol2d { symbol, ink: None })
            .id()
    });
    for _ in 0..200 {
        app.update();
        if scene_of(&app, a).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let own_colors = scene_of(&app, a).expect("never drawn");
    assert_eq!(scene_of(&app, b), Some(own_colors.clone()));
    let red = Color::srgb(0.85, 0.20, 0.15);
    app.world_mut().get_mut::<VelloSymbol2d>(a).unwrap().ink = Some(red);
    app.update();
    let inked = scene_of(&app, a).unwrap();
    assert_ne!(inked, own_colors);
    assert_eq!(scene_of(&app, b), Some(own_colors));
    assert_eq!(app.world().resource::<Assets<VelloSvg>>().len(), 2);
}
```

### Labels

`VelloText2d` takes a `VelloFont` handle, and here the crate has a trap. `VelloFont` has
a constructor, `VelloFont::new`, that takes the font's bytes, and the chapter compiles
the book's font in already. A label in a font made that way draws nothing: only the
crate's font loader registers a font with parley, the layout engine. So the font is
loaded from its file, the same file the chapter compiles in:

```rust
/// The book's font for Vello's labels. It is loaded from the file, not made
/// from the compiled-in bytes: only `bevy_vello`'s font loader registers a
/// font with parley, and a `VelloFont` made with `new` draws nothing.
#[derive(Resource, Clone)]
pub struct VelloLabelFont(pub Handle<VelloFont>);

impl FromWorld for VelloLabelFont {
    fn from_world(world: &mut World) -> Self {
        Self(world.resource::<AssetServer>().load(FONT_PATH))
    }
}

/// The book's font in the crate's assets: the same file as `FONT_BYTES`.
pub const FONT_PATH: &str = "fonts/FiraMono-Medium.ttf";

/// A label that Vello lays out with parley and draws at the size it covers,
/// in every frame.
pub fn vello_label(
    text: impl Into<String>,
    size: f32,
    color: Color,
    font: &VelloLabelFont,
) -> VelloText2d {
    VelloText2d {
        value: text.into(),
        style: VelloTextStyle {
            font: font.0.clone(),
            brush: Brush::Solid(to_peniko(color)),
            font_size: size,
            ..default()
        },
        ..default()
    }
}
```

### Where Vello's drawings stand

`ch09_vello_sheet` draws the symbols three ways, and the symbol sheet's framed cell twice
as large again, with Vello beside the meshes:

```sh
cargo run -p ch09-symbols --example ch09_vello_sheet
```

Both cameras get `VelloView`:

```rust
/// Two views of one world, as in the symbol sheet; each camera with
/// `VelloView` gets Vello's drawings, rendered for its own viewport.
fn spawn_cameras(mut commands: Commands) {
    commands.spawn((LeftCamera, Camera2d, VelloView, Msaa::Sample4));
    commands.spawn((
        RightCamera,
        Camera2d,
        VelloView,
        Camera {
            order: 1,
            ..default()
        },
        Msaa::Sample4,
        Projection::Orthographic(OrthographicProjection {
            scale: 0.25,
            ..OrthographicProjection::default_2d()
        }),
        Transform::from_translation(CELL.extend(0.0)),
    ));
}
```

The three rows load each file three times, and the handle's type picks the loader:

```rust
/// The six symbols three ways: meshes, `bevy_vello`'s loader, the chapter's.
/// The handle's type chooses the loader.
fn spawn_rows(asset_server: Res<AssetServer>, mut commands: Commands) {
    for (i, name) in SYMBOLS.iter().enumerate() {
        let x = -265.0 + 80.0 * i as f32;
        let path = format!("symbols/{name}.svg");
        let mesh: Handle<VectorSymbol> = asset_server.load(&path);
        commands.spawn((Symbol(mesh), Transform::from_xyz(x, 260.0, 0.0)));
        let svg: Handle<VelloSvg> = asset_server.load(&path);
        commands.spawn((VelloSvg2d(svg), Transform::from_xyz(x, 170.0, 0.0)));
        let symbol: Handle<VelloSymbol> = asset_server.load(&path);
        let ink = (*name == "wash").then_some(DOWN);
        commands.spawn((
            VelloSymbol2d { symbol, ink },
            Transform::from_xyz(x, 80.0, 0.0),
        ));
    }
    let captions = [
        ("meshes", 260.0),
        ("VelloSvg2d", 170.0),
        ("VelloSymbol2d", 80.0),
    ];
    for (caption, y) in captions {
        commands.spawn((
            OutlineText::new(caption, 9.0).anchored(-0.5),
            Transform::from_xyz(-265.0 + 80.0 * 6.0 - 30.0, y, 0.0),
        ));
    }
}
```

The cell puts the saw in it twice, as a mesh and as a Vello scene, side by side at
`z` = 0, and in front of each a translucent blue square at `z` = 5, a mesh like the
frame and the labels around it:

```rust
/// The cell: the saw as a mesh and as a Vello scene, a translucent square
/// in front of each (z = 5, the symbols are at 0), and one label twice.
fn spawn_cell(
    asset_server: Res<AssetServer>,
    font: Res<VelloLabelFont>,
    mut commands: Commands,
) {
    let at = |x: f32, y: f32| {
        Transform::from_translation((CELL + Vec2::new(x, y)).extend(0.0))
    };
    let mesh: Handle<VectorSymbol> = asset_server.load("symbols/saw.svg");
    commands.spawn((Symbol(mesh), at(-38.0, 45.0)));
    let symbol: Handle<VelloSymbol> = asset_server.load("symbols/saw.svg");
    commands.spawn((VelloSymbol2d { symbol, ink: None }, at(38.0, 45.0)));
    let square = shapes::Rectangle {
        extents: Vec2::splat(30.0),
        origin: shapes::RectangleOrigin::Center,
        radii: None,
    };
    for x in [-26.0, 50.0] {
        commands.spawn((
            ShapeBuilder::with(&square)
                .fill(Color::srgba(0.20, 0.55, 1.0, 0.85))
                .build(),
            Transform::from_translation((CELL + Vec2::new(x, 35.0)).extend(5.0)),
        ));
    }
    let label = "Mill 87.5 %";
    commands.spawn((OutlineText::new(label, 10.0), at(14.0, -25.0)));
    commands.spawn((vello_label(label, 10.0, INK, &font), at(14.0, -55.0)));
    let captions = [
        ("mesh", -38.0, 6.0),
        ("Vello", 38.0, 6.0),
        ("outline", -76.0, -25.0),
        ("Vello", -76.0, -55.0),
    ];
    for (caption, x, y) in captions {
        let anchor = if x < -70.0 { -0.5 } else { 0.0 };
        commands.spawn((OutlineText::new(caption, 6.0).anchored(anchor), at(x, y)));
    }
    let frame = shapes::Rectangle {
        extents: Vec2::new(160.0, 160.0),
        origin: shapes::RectangleOrigin::Center,
        radii: None,
    };
    commands.spawn((
        ShapeBuilder::with(&frame)
            .stroke((Color::srgb(0.20, 0.55, 1.0), 1.0))
            .build(),
        Transform::from_translation(CELL.extend(-1.0)),
    ));
}
```

![Left, at a zoom of 1, the six symbols in three rows. The meshes, first, draw the tank flat and gray. The second row, through bevy_vello's own loader, draws the tank's gradients but not its shadow, and the inspection symbol without its letters "QC". The third row, through the chapter's loader, has "QC" and draws the washer in red ink. Below, the framed cell. Right, the cell four times as large: the mesh saw lies under its blue square, while the Vello saw stands above its own; the label "Mill 87.5 %" is sharp both as outlines and as Vello text.](../images/screens/ch09_vello_sheet.png)

The second row shows the two losses of `bevy_vello`'s loader that the chapter's loader
repairs or reports: the inspection symbol has lost its letters, and the tank its shadow,
which the third row cannot bring back either. The tank's gradients, which a mesh cannot
hold, are back in both.

The cell answers the question the plan asked first. The blue square in front of the mesh
saw covers it, as `z` says. The square in front of the Vello saw does not: the saw is
drawn over it, though the square's `z` is 5 and the saw's 0. `bevy_vello` renders a
camera's Vello drawings into a texture of its own, the size of the camera's viewport, and
draws that texture over the camera's image after Bevy's 2D pass, which has drawn every
mesh of the camera, sorted by `z`, and before post-processing. Vello's drawings are
sorted by `z` among themselves, and stand above all of the camera's meshes. A
schematic that used both would be drawn in two bands: the meshes, then everything Vello
draws. A selection frame, a highlight or a slot of the conveyor drawn as a mesh would
lie under every Vello symbol.

What must stand in front of Vello's drawings needs a later camera, as the twin's
schematic already has one camera after another (the section on the twin), or Bevy UI,
which a camera draws after its 2D pass and Vello's texture. Within one camera there is no
`z` that puts a mesh in front of a Vello drawing.

The right view's labels are the second answer. Zoomed four times, the Vello label is as
sharp as the outline label, with no atlas level to choose: parley lays it out, and Vello
draws its glyphs at the size they cover, every frame. With [Z] the right view zooms to
2, 4 or 8 times, and both stay sharp at every zoom.

### What a frame costs

The mesh road pays when a symbol loads and when a label changes; Vello pays in every
frame, at the size the drawings cover. `ch09_vello_costs` puts 100 to 5,000 symbols and
100 or 1,000 labels in a grid that fills the view, as meshes and by Vello. It renders
offscreen at 1280 by 720 pixels with four samples per pixel, without a window, which
would pace the frames to the display, and waits for the GPU at the end of every frame,
as Chapter 12's particle budget does, so that a frame's time includes the GPU's work:

```sh
cargo run -p ch09-symbols --example ch09_vello_costs
```

```text
drawn              count   frame time: mean    worst
nothing                0        1.33 ms     1.61 ms
symbols, meshes      100        1.41 ms     1.93 ms
symbols, Vello       100        2.20 ms     2.65 ms
symbols, meshes     1000        1.48 ms     1.87 ms
symbols, Vello      1000        2.74 ms     3.40 ms
symbols, meshes     5000        2.00 ms     2.85 ms
symbols, Vello      5000        6.23 ms     6.71 ms
labels, outlines     100        1.50 ms     1.90 ms
labels, Vello        100        2.44 ms     3.00 ms
labels, outlines    1000        2.33 ms     2.94 ms
labels, Vello       1000        6.37 ms     7.67 ms
```

The figures are from the M4 Pro the book was measured on, the mean of 120 frames after 60
of warm-up; three runs agreed within 0.15 ms in the means, 0.25 ms for 1,000 Vello labels.
Vello costs about 0.9 ms a frame before it draws anything, its compute passes and the
canvas, and then about 0.8 µs per symbol per frame. A mesh symbol costs about 0.1 µs:
5,000 symbols take 0.7 ms as meshes and 4.9 ms through Vello. Labels differ more:
`VelloText2d` is laid out by parley in every frame, about 4.4 µs per label per frame,
5 ms a frame for 1,000 of them. An outline label costs about 0.9 µs per frame once it is
built; its price is the 8 to 17 µs per character it takes to build, paid when the text
changes. A value that changes every frame costs Vello nothing more; one that changes
once a second is far cheaper as outlines.

None of it is much for a schematic of a few hundred elements: Vello's frame stays under
3 ms up to a thousand symbols. The difference grows with the drawing, and with the zoom
too: Vello's work follows the area its drawings cover, while a mesh's barely changes.

### Which road for the schematic

The twin's schematic stays on meshes, for four reasons this section measured or showed:

- **Layering.** The schematic's selection frame, the conveyors' slots and the status
  fills are meshes that must stand in front of or behind a symbol, by `z`. With Vello
  every symbol would stand above all of them.
- **Parts that move.** A Vello symbol is one scene; turning the saw's blade would need a
  sink that writes each part into a scene of its own, and an entity per part, which is
  the mesh loader again with Vello's encoding in place of lyon's.
- **Picking.** Mesh picking hits a symbol's triangles; `bevy_vello`'s picking, its
  bounding box.
- **Cost.** Every frame against once, at a size of drawing where neither matters yet.

Vello is the better tool for what the meshes cannot do: gradients and drawings made by
designers, a view that is mostly vector artwork, text that stays sharp at any zoom
without atlas levels, and Lottie animations. With both in one program, draw the model's
elements as meshes, and give Vello what lies above them all, or a camera of its own.

## When not to use these tools

**Elements with identity and state.** A station's body, a conveyor, a sensor: those are
lyon shapes on the model's entities (Chapter 8). A symbol decorates them.

**Drawings that are mostly gradients, blurs and images.** Draw the gradients with Vello;
rasterize blurs and images with resvg, at the resolution the view needs.

**Labels at a fixed screen size.** `Text2d` or UI text is simpler and has the best small
text.

**Debug overlays and live traces.** Gizmos (Volume 1, Chapter 19) or
`bevy_vector_shapes` (Chapter 8).

**Plots.** `egui_plot` (Chapter 2).

**Thousands of changing values.** Neither outline text nor a layout per level scales to
that; a text atlas of your own, or values shown in a table, do.

## Common pitfalls

- **Expecting `Text2d` to follow the zoom.** It rasterizes for the window's scale factor,
  never the camera's projection; magnified, it blurs.
- **Following the zoom continuously.** Every font size is an atlas of its own; round the
  size to a few levels.
- **Loading SVG files with the system's fonts.** Labels then depend on the machine. Give
  usvg the fonts the drawing needs, and nothing else.
- **Assuming every SVG feature survives.** Gradients, filters, masks, clip paths and
  images do not become triangles, and Vello skips filters and masks too. Read the
  loaders' warnings, or rasterize.
- **Loading symbols with `bevy_vello`'s SVG loader.** It parses without fonts, and the
  text in a drawing vanishes. Parse with the fonts the drawing needs, as the chapter's
  `VelloSymbol` loader does.
- **Putting a mesh in front of Vello with `z`.** Vello draws over every mesh of its
  camera, whatever their `z`. Use a later camera, or UI.
- **Making a `VelloFont` with `new`.** Its labels draw nothing; load the font through the
  asset server.
- **A `VelloScene2d` per entity for many copies of a drawing.** Every one is copied to the
  render world in every frame; share a `VelloSvg` asset instead.
- **Tinting a colored symbol.** A material multiplies the vertex colors: black stays
  black. Load symbols you want to recolor with `monochrome`.
- **Rotating a part around the wrong point.** A part turns around its pivot, the middle
  of its group's bounding box. Draw a turning part symmetric around its axis, or give it
  an invisible circle that centers its box.
- **Rasterizing large images every zoom step.** Time and memory grow with the square of
  the size: a 1024-pixel image is 4 MiB.
- **Forgetting `-- --demo`.** Program arguments go after `--` with `cargo run`, and with
  the book's screenshot tool too.

## Summary

- A vector renderer rasterizes a drawing every frame at its size; a tessellator turns it
  into triangles once; a rasterizer into an image once. Only the first two stay sharp
  under any zoom; a rasterizer keeps every SVG feature, Vello all but filters, masks and
  patterns, a tessellator paths and flat colors.
- usvg simplifies an SVG file to groups and paths, with styles, references, transforms
  and text resolved; give it the fonts the drawing needs, through a font resolver of
  your own.
- The chapter's loader tessellates the paths with lyon into a body and named parts, with
  colors in the vertices; what a mesh cannot show is averaged or left out, and reported.
  A symbol costs a few hundred vertices and a few hundredths of a millisecond, once.
- Symbols are meshes: they sort by `z`, pick by their triangles, recolor through
  materials, and move their parts by transforms, driven by the model.
- `Text2d` blurs under a zoomed camera. Rasterize it again per power-of-two zoom level,
  or draw labels as outlines at about 10 µs per character.
- resvg draws what tessellation cannot, at a resolution fixed when it rasterizes, with
  time and memory growing with the square of the size.
- Annotations in the drawing are lyon shapes and outline text in world space; keys are
  Bevy UI in screen space; a scale bar follows the projection's scale.
- `bevy_vello` 0.15 draws the same symbols and labels, with gradients and sharp text at
  any zoom, for about 0.9 ms a frame plus 0.8 µs per symbol and 4.4 µs per label. Parse
  its symbols with your fonts, share one scene per symbol and ink, and remember that it
  draws over every mesh of its camera.

## Exercises

1. **A symbol of your own.** Draw a symbol for a robot cell in a drawing program, export
   it as plain SVG, and put it above a station. Edit it while the program runs.
   *Hint:* hot reloading; save with a `part-arm` group, and turn it.

2. **Exact gradients.** Draw a two-stop linear gradient exactly with vertex colors.
   *Hint:* tessellate the path, then cut it with lyon or by hand along the lines where
   the gradient starts and ends, so that every triangle lies in one piece, and compute
   each vertex's color from its position.

3. **Values that change.** Show each station's queue length under its body, updated
   every second, first with `OutlineText`, then with `SharpText`, and compare the frame
   times with a hundred stations.
   *Hint:* `OutlineCost`; and `bevy::diagnostic::FrameTimeDiagnosticsPlugin`.

4. **Mipmapped symbols.** Rasterize the tank at 64, 128, 256 and 512 pixels once, and
   show the image that matches the current zoom.
   *Hint:* four images, one sprite, `ZoomLevel`.

5. **A dimension that follows.** Make a dimension line between two stations that you can
   drag, so that its value updates as the stations move.
   *Hint:* `Dimension` redraws on `Changed<Dimension>`; Volume 1, Chapter 22 drags
   entities.

6. **Parts for Vello.** Turn the saw's blade in a Vello symbol: write a `RenderSink` that
   sends what lies inside a `part-*` group into a scene of its own, and give each part an
   entity, centered on its pivot as the mesh loader does.
   *Hint:* `RenderSink` has two more methods, `begin_group` and `end_group`, which
   `vello_svg` calls around every group; a usvg group has an `id` and an
   `abs_bounding_box`.

7. **A frame in front.** Draw a selection frame around a Vello symbol that stands in
   front of it.
   *Hint:* a second camera with a higher `order`, the same projection and transform, no
   clear color, and a render layer of its own for the frame.
