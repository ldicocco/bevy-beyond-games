# Reflection, Serialization and BSN Scenes

Sooner or later, every tool needs code that works with types it has never heard of.
An inspector panel lists the fields of whatever component you clicked. A "save
project" button writes the state of a production line to disk and reads it back next
week, after you added three new components. A remote dashboard (Chapter 17) asks a
running simulation for "the `Station` component of entity 42" as JSON. None of these
can be written with ordinary generic Rust, because the code that does the work is
compiled long before it learns which types it will meet.

Rust has no built-in runtime reflection: once compiled, a `Station` is a block of bytes
with a `TypeId`. Bevy adds an opt-in reflection system, `bevy_reflect`, and builds two
important features on top of it: *world serialization*, which turns entities and
resources into a text file and back, and the Bevy Remote Protocol. This chapter covers
reflection and world serialization first.

The second half of the chapter is about a related but different problem: *describing*
entity trees. A plant layout, a dialog box or a dashboard is a hierarchy of entities
with components, cross-references and assets. Spawning such structures with tuples and
`children![]` works, but it does not compose: you cannot take "a standard station",
change one field and reuse the rest. **BSN**, the Bevy Scene Notation introduced in
Bevy 0.19, solves this with a small declarative language embedded in Rust. Chapter 21
builds entire user interfaces with it.

**In this chapter you will learn:**

- why reflection exists, what `#[derive(Reflect)]` generates, and how the type
  registry turns "a type I know nothing about" into usable functions;
- the difference between `PartialReflect` and `Reflect`, and when you get a "dynamic"
  proxy instead of a real value;
- how to read and edit any component by name and field path, and how to
  (de)serialize reflected values to RON;
- how to snapshot part of a `World` with `DynamicWorldBuilder`, save it, and restore
  it with correct entity remapping;
- how to describe entity hierarchies with `bsn!` and `bsn_list!`: patches,
  composition, `#Name` references, relationships, templates and scene components;
- how observers and the new `Ready` event let a scene carry its own behavior.

## Why reflection?

Imagine you want an inspector: click an entity, see all of its components and their
fields, edit a number. In Python you would call `vars(obj)` and `setattr`. In Rust the
compiler has erased all of that information. You can store components as `Box<dyn Any>`
and ask for their `TypeId`, but you cannot ask a `dyn Any` which fields it has.

Reflection fills the gap with code generated at compile time. When you write
`#[derive(Reflect)]` on a struct, a macro generates, among other things:

- an implementation of `Reflect` (and `PartialReflect`) that exposes the value through
  a uniform, dynamic interface: "give me field number 2", "give me the field named
  `gain`", "apply this other value on top of yourself";
- an implementation of `Struct` (or `TupleStruct`, or `Enum`, depending on the item)
  with methods like `field_len`, `name_at` and `field_at`;
- static type information (`TypeInfo`): the type's path, its kind, and for each field
  its name and type;
- `FromReflect`, which builds a real value of the type from any reflected
  representation;
- `GetTypeRegistration`, which knows how to describe the type to a registry.

Two layers are worth keeping apart. The **value layer** is the set of traits above:
anything that implements them can be inspected and modified at run time through a
`&dyn PartialReflect`. The **type layer** is the `TypeRegistry`, a map from `TypeId`
(and from type path strings like `"ch15_reflect_inspector::Station"`) to a
`TypeRegistration`. A registration holds the `TypeInfo` plus a bag of **type data**:
small structs of function pointers that know how to perform a trait's operations on
values of that type. `ReflectDefault` can create a default value; `ReflectComponent`
can insert, read, mutate and remove the component on an entity; `ReflectSerialize`
can call the type's `serde` implementation. Type data is how dynamic code gets access
to *traits*, which a `dyn Reflect` alone cannot provide.

![The derive registers a TypeRegistration in the AppTypeRegistry; inspectors, serializers, world snapshots and the remote protocol all look types up there.](../images/ch15-type-registry.svg)

If you know C# or Java, this is their reflection, with two differences. It is opt-in
per type (no derive, no metadata), and it is mostly *data-model* reflection: you get
fields, variants and elements, but not arbitrary methods (Bevy has an optional
`reflect_functions` feature for registering callable functions, which we will not use).

## Deriving Reflect

The first example of this chapter is a small "inspector" that manipulates
production-line components purely through reflection. The full program is in
`code/examples/examples/ch15_reflect_inspector.rs`. Here are its types:

```rust
{{#include ../../code/examples/examples/ch15_reflect_inspector.rs:types}}
```

A few rules are visible here:

- **Every field must itself be reflectable.** Primitives, `String`, `Vec<T>`,
  `Option<T>`, `HashMap`, the glam math types, `Entity`, `Handle<T>` and most Bevy
  types already are. `StationState` and `Calibration` derive `Reflect` because they
  appear inside `Station`. They are not components; reflection does not care.
- **`#[reflect(...)]` on the type registers type data.** `#[reflect(Component)]`
  registers `ReflectComponent`, `#[reflect(Default)]` registers `ReflectDefault` (which
  requires the type to implement `Default`). Each name `X` in the list refers to a type
  called `ReflectX` that must be in scope; the Bevy prelude exports the common ones.
- **`#[derive(Component)]` and `#[derive(Reflect)]` are independent.** A component that
  does not derive `Reflect` works perfectly in systems; it is merely invisible to
  inspectors, to world serialization and to the remote protocol.

The attributes you will use most often:

| Attribute | Effect |
|---|---|
| `#[reflect(Component)]` | registers `ReflectComponent` (dynamic access on entities) |
| `#[reflect(Resource)]` | marks a reflected resource; also registers `ReflectComponent` |
| `#[reflect(Default)]` | registers `ReflectDefault` |
| `#[reflect(ignore)]` on a field | hides the field from reflection entirely |
| `#[reflect(skip_serializing)]` on a field | reflected, but not written to files |
| `#[reflect(opaque)]` on a type | treat the type as one indivisible value |

> [!NOTE]
> **Changed in 0.19:** resources are stored as components on singleton entities, so a
> reflected resource is also a reflected component. In 0.20, `ReflectResource` is just a
> marker type data, and registering it automatically registers `ReflectComponent` for
> the same type.

## The type registry and automatic registration

A type's registration has to get into a registry before anybody can look it up. In a
Bevy app, that registry is the `AppTypeRegistry` resource: a cheaply clonable handle
(`Arc<RwLock<TypeRegistry>>`) that you lock with `.read()` or `.write()`.

```rust
{{#include ../../code/examples/examples/ch15_reflect_inspector.rs:app}}
```

With Bevy's default features, **you do not register your own types**. The
`reflect_auto_register` feature (part of the `default_app` feature collection) collects
every type that derives `Reflect` at program start, using the `inventory` crate on
supported platforms (Linux, macOS, Windows, iOS, Android, FreeBSD, WebAssembly).
`App::new()` then inserts an `AppTypeRegistry` that already contains all of them. Two
exceptions remain. Generic types must be registered for each concrete instantiation you
need, because the compiler only generates code for the ones you use:
`app.register_type::<RingBuffer<f32>>()`. And if you build with
`default-features = false` and do not enable `reflect_auto_register` (Chapter 28), you
call `app.register_type::<Station>()` for every type yourself. Much older code calls
`register_type` everywhere because automatic registration did not exist yet; with the
default features those calls are harmless but unnecessary.

With the registry in hand, the inspector prints what it knows about `Station`:

```rust
{{#include ../../code/examples/examples/ch15_reflect_inspector.rs:type_info}}
```

`get_with_short_type_path` looks a type up by its short name (it returns `None` if two
registered types share that short name; `get_with_type_path` takes the full path).
`type_info()` returns the static `TypeInfo`; `as_struct()` narrows it to `StructInfo`,
which can list fields. Finally, `registration.data::<T>()` asks for a piece of type
data. The first part of the output:

```text
== 1. Type information ==
ch15_reflect_inspector::Station (Struct)
  .cycle_time_s: f32
  .state: ch15_reflect_inspector::StationState
  .calibration: ch15_reflect_inspector::Calibration
  type data: ReflectComponent=true ReflectDefault=true
```

Note the full type path: it starts with the crate name. For a binary example, the
crate is the example itself.

## PartialReflect, Reflect and dynamic values

Every reflected value can be viewed as a `&dyn PartialReflect`. Its central method is
`reflect_ref()`, which tells you what *kind* of value you are holding and gives you
the matching sub-trait:

```rust,ignore
match value.reflect_ref() {
    ReflectRef::Struct(s) => { /* s.field("gain"), s.field_at(1), s.name_at(1) */ }
    ReflectRef::TupleStruct(t) => { /* t.field(0) */ }
    ReflectRef::Enum(e) => { /* e.variant_name(), e.field("parts_per_hour") */ }
    ReflectRef::List(l) => { /* l.get(2), l.len() */ }
    ReflectRef::Opaque(v) => { /* a leaf: f32, String, Entity, ... */ }
    _ => { /* Tuple, Array, Map, Set, Function */ }
}
```

Why two traits? Because reflection can also describe values that are *not* any
concrete Rust type. A deserializer that reads a `Station` without knowing the type at
compile time cannot write into a `Station` directly; it collects the fields it finds
into a `DynamicStruct`: a list of named fields that *represents* a `Station` but is not
one. A dynamic value supports the whole `PartialReflect` interface (you can read its
fields, apply it to a real `Station`, serialize it again), but it cannot be downcast to
`Station`, because there is no `Station` in memory. Dynamic values are also how you
express *partial* data, such as "only these two fields", which no Rust struct can hold.
That is the difference:

- `PartialReflect`: "I can be inspected and patched through reflection." Implemented by
  every reflected type *and* by the dynamic proxies (`DynamicStruct`, `DynamicEnum`,
  `DynamicList`, ...).
- `Reflect`: "I am exactly one concrete Rust type." Adds downcasting
  (`downcast_ref::<Station>()`) and is the trait used with the type registry.

`try_as_reflect()` goes from the first to the second when possible, and
`FromReflect::from_reflect` converts any complete representation, dynamic or not, into
a real value. You will see all three in the round trip below.

> [!NOTE]
> **Changed in 0.20:** `PartialReflect::to_dynamic()` (which clones a value into its
> dynamic form) and the per-kind helpers such as `to_dynamic_struct()` now return a
> `Result` instead of panicking when an opaque value cannot be cloned.

## Reading any component of any entity

Here is the heart of an inspector: print every reflectable component of an entity,
without the function knowing a single component type.

```rust
{{#include ../../code/examples/examples/ch15_reflect_inspector.rs:dump_entity}}
```

Follow the chain of lookups, because it is the pattern behind every reflection-based
tool in Bevy:

1. `entity_ref.archetype().components()` lists the entity's components as
   `ComponentId`s (Chapter 2): the World's own, dense numbering of component types.
2. `world.components().get_info(id)` returns the `ComponentInfo`, which knows the Rust
   `TypeId` (if the component has one; components can also be created at run time).
3. The registry maps the `TypeId` to a registration. No registration means the type
   does not derive `Reflect`, and we skip it.
4. `ReflectComponent` is the type data that knows how to fetch *this* component type
   from an entity. `reflect(entity_ref)` returns `Option<&dyn Reflect>`.
5. `print_fields` walks the value with `reflect_ref()`, recursing into the fields of a
   struct (`iter_fields()` yields each field's name and value) and printing everything
   else with its reflected `Debug` output.

`ReflectComponent` deserves a closer look. Internally it is a struct of function
pointers (`insert`, `apply`, `reflect`, `reflect_mut`, `remove`, `take`, `contains`,
`copy`, `map_entities`, ...). The `#[reflect(Component)]` attribute instantiates
generic functions like `|entity| entity.get::<Station>()` for your type and stores
pointers to them in the registry. It is a hand-built vtable for "being a component",
which is exactly what a `dyn Reflect` cannot carry on its own.

The spawned entity and the result:

```rust
{{#include ../../code/examples/examples/ch15_reflect_inspector.rs:spawn}}
```

```text
== 2. Inspect 'Press 1' without knowing its types ==
Press 1 (7v0):
  Station.cycle_time_s = 12.5
  Station.state = Running { parts_per_hour: 288.0 }
  Station.calibration.offset = -0.4
  Station.calibration.gain = 1.0
  TemperatureSensor.celsius = 61.0
  TemperatureSensor.alarm_above = 80.0
  TemperatureSensor.history = [58.5, 60.2, 61.0]
```

The example skips `Name` (it prints it as the heading instead), but `Name`, `ChildOf`,
`Transform` and nearly all of Bevy's own components are reflected and registered just
like yours. Note the entity id `7v0`: even an `App` without plugins already contains
entities, because since 0.19 every resource lives on an entity of its own.

## Addressing fields with paths

An inspector needs to say "this field" in a way that can be stored in a text box, a
script or a network message. Reflection paths do this with familiar syntax, through the
`GetPath` trait (implemented for every `Reflect` type, including `dyn Reflect`):

| Path | Meaning |
|---|---|
| `.cycle_time_s` or `cycle_time_s` | struct field by name (leading `.` optional) |
| `#0` | struct field by index |
| `.0` | tuple or tuple-struct element |
| `[2]` | list or array element |
| `.calibration.gain`, `.history[1]` | chained |

`value.path::<f32>("calibration.gain")` returns a typed reference;
`reflect_path_mut("calibration.gain")` returns a `&mut dyn PartialReflect`. Enum fields
are addressed with the struct or tuple syntax of the *current* variant; there is no
pattern matching in paths. Parsing a path costs a little; if you use the same path
every frame, parse it once into a `ParsedPath`.

The inspector combines paths with deserialization to build a tiny command language:
"set this field of this component on this entity to this value, written in RON". The
value is text, so we need to turn it into a value of the field's type, whatever that
is. The field knows its own type through `get_represented_type_info()`, and
`TypedReflectDeserializer` can deserialize any registered type given its registration:

```rust
{{#include ../../code/examples/examples/ch15_reflect_inspector.rs:set_field}}
```

Step 3 uses `reflect_mut`, which returns `Mut<dyn Reflect>`: the same smart pointer you
get from `Query<&mut T>`. Writing through it bumps the component's change tick, so a
system with `Changed<Station>` will notice an edit made by the inspector. Step 5 uses
`try_apply`, the reflective version of assignment: it copies the value field by field
and fails, instead of panicking, if the shapes do not match.

The script and its output:

```rust
{{#include ../../code/examples/examples/ch15_reflect_inspector.rs:script}}
```

```text
== 3. Edit fields by path ==
ok    Station.cycle_time_s = 11.0
ok    Station.calibration.gain = 1.02
ok    Station.state = Fault(17)
ok    TemperatureSensor.history[0] = 59.0
error Station.calibration.gain: Expected float
error Station.speed: Error accessing element with `.speed` access(offset 5): The struct accessed doesn't have a `speed` field
error Conveyor.speed: Conveyor is not a registered component
Press 1 (7v0):
  Station.cycle_time_s = 11.0
  Station.state = Fault(17)
  Station.calibration.offset = -0.4
  Station.calibration.gain = 1.02
  TemperatureSensor.celsius = 61.0
  TemperatureSensor.alarm_above = 80.0
  TemperatureSensor.history = [59.0, 60.2, 61.0]
```

Look at what just happened. With about forty lines of code that mention no component
type, we changed an `f32`, a nested field, an enum variant (`Running` became
`Fault(17)`: the RON text was deserialized as a `StationState`, because that is the
field's type) and a `Vec` element, and we got sensible errors for a type mismatch, an
unknown field and an unknown component. Every editor, inspector and scripting bridge in
the Bevy ecosystem is a more polished version of this function. Volume 2, Chapter 4
uses one such bridge to move a line's rules into scripts, and Volume 3 builds full
inspectors on the same reflection data.

## Serializing reflected values

Reflection provides serialization without `#[derive(Serialize, Deserialize)]`: the
serializers walk the reflected structure and call `serde` on the leaves. There are
four entry points in `bevy::reflect::serde`:

- `ReflectSerializer::new(value, &registry)` writes a one-entry map from the full type
  path to the value, so a reader can tell what it is.
- `TypedReflectSerializer::new(value, &registry)` writes only the value; the reader
  must know the type.
- `ReflectDeserializer::new(&registry)` reads the map form and looks the type up by its
  path.
- `TypedReflectDeserializer::new(registration, &registry)` (or `::of::<T>(&registry)`)
  reads the bare form for a known type.

They are `serde` adapters, so they work with any format: RON (the Bevy convention),
JSON (the remote protocol uses this), or binary formats such as `postcard`.

```rust
{{#include ../../code/examples/examples/ch15_reflect_inspector.rs:round_trip}}
```

```text
== 4. RON round trip ==
ReflectSerializer:      {"ch15_reflect_inspector::Station":(cycle_time_s:11.0,state:Fault(17),calibration:(offset:-0.4,gain:1.02))}
TypedReflectSerializer: (offset:-0.4,gain:1.02)
full document -> ch15_reflect_inspector::Station (a real Reflect: true)
  downcast to Station, cycle_time_s = 11
partial patch -> bevy_reflect::DynamicStruct (represents Calibration: true, a real Reflect: false)
  Calibration::from_reflect(patch) is_some: false
  after apply: Calibration { offset: -0.4, gain: 0.98 }
'Press 2' got a Station with gain 1.02
```

The complete document comes back as a real `Station`, not as a dynamic value. The
reflect deserializers first build the dynamic representation and then, if the type has
`ReflectFromReflect` type data (every `#[derive(Reflect)]` type registers it), convert
it with `FromReflect`. Older documentation says that you always get a dynamic value;
in 0.20 you get one only when the conversion fails. That is what happens to the
*partial* document `(gain: 0.98)`: `Calibration` has two fields, and although it
derives `Default`, it lacks `#[reflect(Default)]`, so `FromReflect` cannot build one
and you receive a `DynamicStruct` that represents a `Calibration`. You cannot
downcast it, but you can `apply` it on top of a real value, which changes exactly the
fields it contains. Partial documents used as patches are a
simple and robust way to implement "settings overrides" or remote edits.

(If a struct has `#[reflect(Default)]`, its `FromReflect` starts from `Default::default()`
and fills in whatever fields are present, so even partial documents become real
values. `Station` has it; that is why the example uses `Calibration` for the patch.)

`ReflectComponent::insert` inserts any reflected value as a component (internally it
calls `FromReflect`, falling back to `ReflectDefault` or `ReflectFromWorld` plus
`apply`). The `EntityCommands` and `EntityWorldMut` methods
`insert_reflect(Box<dyn PartialReflect>)` do the same through the `AppTypeRegistry`.

The type path is the key in the serialized map. Rename the struct or move it to another
module and old files stop loading. For data you intend to keep, give the type a stable
path with `#[type_path = "plant"]` (the module part; the type name is appended), as the
next example does.

## World serialization: snapshots of the ECS

Reflection works on one value at a time. **World serialization** applies it to whole
sets of entities and resources: "take these entities, with all their reflectable
components, plus these resources, and turn them into a document". Typical uses outside
games are checkpoints of a long simulation, "save project" in a tool, test fixtures,
and exchanging a configured plant layout between machines. Volume 2, Chapter 3 saves
and restores whole scenarios of a digital twin with the `moonshine-save` crate.

> [!NOTE]
> **Changed in 0.19:** this feature used to be called "scenes" and lived in
> `bevy_scene`. It moved to the `bevy_world_serialization` crate (`bevy::world_serialization`)
> and was renamed, because "scene" now means BSN: `DynamicScene` became `DynamicWorld`,
> `DynamicSceneBuilder` became `DynamicWorldBuilder`, `Scene` became `WorldAsset`,
> `SceneRoot` and `DynamicSceneRoot` became `WorldAssetRoot` and `DynamicWorldRoot`,
> `SceneSpawner` became `WorldInstanceSpawner`, and `SceneFilter` became `WorldFilter`.
> The file format and the `.scn.ron` extension are unchanged.

The central type is `DynamicWorld`, and it is refreshingly plain:

```rust,ignore
pub struct DynamicWorld {
    pub resources: Vec<Box<dyn PartialReflect>>,
    pub entities: Vec<DynamicEntity>,
}
pub struct DynamicEntity {
    pub entity: Entity, // the id in the world it was taken from
    pub components: Vec<Box<dyn PartialReflect>>,
}
```

It is a reflected copy of part of a world, detached from any world. You can serialize
it, keep it in memory as an undo checkpoint, or write it into a world (the same or
another one).

The second example, `code/examples/examples/ch15_world_snapshot.rs`, runs a small
line for 25 simulated seconds, saves it, and restores it in a brand-new app. Its
components introduce two new ideas:

```rust
{{#include ../../code/examples/examples/ch15_world_snapshot.rs:components}}
```

`Station::utilization` is marked `#[reflect(skip_serializing)]`: it is derived data,
recomputed every tick, and does not belong in a file. On load, skipped fields get their
`Default` value. `Conveyor` holds two `Entity` values, and the `#[entities]` attribute
(an attribute of the `Component` derive) tells Bevy that these fields must be rewritten
when entity ids change. We will see why in a moment. `LiveTelemetry` is runtime-only
data that we will keep out of the snapshot with a filter.

### Building a snapshot

```rust
{{#include ../../code/examples/examples/ch15_world_snapshot.rs:save}}
```

`DynamicWorldBuilder::from_world` borrows the world and a registry. You then decide
*which* entities to extract (`extract_entity`, `extract_entities` with any iterator,
typically from a query) and *which component and resource types* to keep. The defaults
are permissive: every component and resource that has `ReflectComponent` or
`ReflectResource` type data. Filters narrow that down: `deny_component::<T>()`,
`allow_component::<T>()`, `deny_all_resources()` followed by `allow_resource::<T>()`,
or a complete `WorldFilter` via `with_component_filter`. Filters apply at extraction
time, so set them before calling `extract_*`. Components that are not reflected are
silently skipped, which is convenient and occasionally surprising (see the pitfalls).
`build()` produces the `DynamicWorld`, and `serialize(&registry)` writes it as pretty
RON. (`DynamicWorld::from_world(&world)` is the "everything, unfiltered" shortcut.)

The run and the beginning of the file:

```text
== original world after 25 s ==
shift clock: 25 s
  36v0 Press   produced  6, progress 1 s, utilization 0.96 (in Line A)
  37v0 Oven    produced  4, progress 1 s, utilization 0.96 (in Line A)
  38v0 Packer  produced  8, progress 1 s, utilization 0.96 (in Line A)
  39v0 Belt 1  Press (36v0) -> Oven (37v0)
  40v0 Belt 2  Oven (37v0) -> Packer (38v0)

== saved 77 lines of RON to ch15_line_snapshot.scn.ron; it begins ==
(
  resources: {
    "plant::ShiftClock": (
      elapsed_s: 25.0,
    ),
  },
  entities: {
    4294967255: (
      components: {
```

The format is readable: a `resources` map keyed by type path, and an `entities` map
keyed by the entity's id in its 64-bit form (index and generation packed together;
`4294967255` is `40v0`, the second belt), each with a `components` map. Further down
in the same file, the Press and the line itself look like this:

```ron
    4294967259: (
      components: {
        "bevy_ecs::hierarchy::ChildOf": (4294967260),
        "bevy_ecs::name::Name": "Press",
        "plant::Station": (
          cycle_time_s: 4.0,
          progress_s: 1.0,
          produced: 6,
        ),
      },
    ),
    4294967260: (
      components: {
        "bevy_ecs::hierarchy::Children": ([
          4294967259,
          4294967258,
          4294967257,
          4294967256,
          4294967255,
        ]),
        "bevy_ecs::name::Name": "Line A",
        "plant::ProductionLine": (),
      },
    ),
```

The `plant::` prefix comes from `#[type_path = "plant"]`. `utilization` is absent, and
`LiveTelemetry` was filtered out. `ChildOf` and `Children` are ordinary reflected
components, so the hierarchy is part of the snapshot.

### Restoring, and why entities must be remapped

An `Entity` is an index into one particular world's storage plus a generation counter
(Chapter 2). The key `4294967259` in the file meant "the Press" only in the world that
wrote it. In a fresh app those indices may already be taken. This is the same
problem you meet when merging two database dumps that use auto-increment surrogate
keys: every foreign key must be translated.

```rust
{{#include ../../code/examples/examples/ch15_world_snapshot.rs:load}}
```

`WorldDeserializer` is a `serde` seed, like the reflect deserializers. Its second field,
`load_from_path`, receives the `AssetServer`: since 0.19, asset handles inside
serialized worlds are stored as asset paths, and the deserializer asks the asset server
to load them again. (This is why the app has `AssetPlugin` even though it has no
window. Assets referenced from snapshots must derive `Reflect`.)

`write_to_world` then does three things. It spawns one new entity per saved entity and
records the pair in `entity_map` (you can also pre-fill the map to write *onto*
existing entities). It inserts each component through
`ReflectComponent::apply_or_insert_mapped`, which calls the component's `map_entities`
to translate every `#[entities]` field through the map. And it inserts the resources.
`ChildOf` declares its entity field the same way, which is why the hierarchy survives.
The restored run:

```text
entity map (file -> world): 40v0->43v0 39v0->44v0 38v0->45v0 37v0->46v0 36v0->47v0 35v0->48v0

== restored world, 5 s later ==
shift clock: 30 s
  45v0 Packer  produced 10, progress 0 s, utilization 1.00 (in Line A)
  46v0 Oven    produced  5, progress 0 s, utilization 1.00 (in Line A)
  47v0 Press   produced  7, progress 2 s, utilization 0.93 (in Line A)
  43v0 Belt 2  Oven (46v0) -> Packer (45v0)
  44v0 Belt 1  Press (47v0) -> Oven (46v0)
```

The eight unrelated entities pushed the line to different ids (the Press went from
`36v0` to `47v0`), yet every conveyor still connects the right stations and every
station still belongs to "Line A". The counters continue where they stopped: 25 seconds
of history plus 5 new ones. `utilization` was recomputed by the first tick after the
restore.

### Spawning snapshots as assets

A `DynamicWorld` is also an `Asset`, and the `WorldSerializationPlugin` (included in
`DefaultPlugins`) registers a loader for `.scn` and `.scn.ron` files. That gives a
second, declarative way to use snapshots: put a `DynamicWorldRoot(handle)` component
on an entity, and the plugin spawns a fresh copy of the snapshot's entities as
children of it once the asset has loaded. Each copy gets its own entity map, so you can
instantiate the same file many times:

```rust
{{#include ../../code/examples/examples/ch15_world_snapshot.rs:instances}}
```

In a real application the handle would come from
`asset_server.load("layouts/line_a.scn.ron")`, and hot reloading (Chapter 16) would
respawn the instance when the file changes. `WorldInstanceReady` is an entity event
triggered on the root entity when its instance has been spawned.

```text
instance ready under 69v0: 1 root entity
instance ready under 70v0: 1 root entity

== after spawning the asset twice: 3 lines, 9 stations ==
```

`WorldAsset` and `WorldAssetRoot` are the counterparts for a *non-dynamic* world: a
complete `World` stored as an asset, which is what the glTF loader produces for 3D
models.

## BSN: describing entity trees

World serialization captures *state*. BSN describes *structure*: what a station, a
plant layout or a settings dialog looks like when it is created. You have been
writing such descriptions since Chapter 2, as tuples of components and `children![]`.
That style has three weaknesses that grow with the size of the hierarchy:

- **No partial overrides.** A function returning a bundle for "a standard station"
  cannot be reused with just the cycle time changed: inserting `Station { .. }` again
  replaces the whole component, so the caller must restate every field.
- **Cross-references are awkward.** A conveyor needs the `Entity` ids of the two
  stations it connects, which exist only after they are spawned. You end up spawning in
  a careful order and threading ids through function arguments.
- **Assets need plumbing.** Anything with a `Handle` needs the `AssetServer` or
  `Assets<T>`, so helpers sprout extra parameters.

BSN addresses all three. If you have used React components with props, or HTML with
CSS overrides, the ideas will feel familiar: small reusable descriptions, composed into
bigger ones, each layer overriding only what it mentions.

> [!NOTE]
> **Changed in 0.20:** BSN's syntax changed after its 0.19 debut. Scene references now
> need an `@` prefix (`@station()`, `@my_scene`, `@{expr}`), entities in lists are
> separated by `--` instead of commas, `template_value(...)` is no longer needed (write
> the value or constructor call directly), and enums no longer need `VariantDefaults`
> but must specify all fields of a variant. Code written for 0.19 looks noticeably
> different.

### A first scene

A *scene* is any value implementing the `Scene` trait, and the `bsn!` macro is the
convenient way to write one. This is the base description of a station from the third
example, `code/examples/examples/ch15_bsn_plant_layout.rs`:

```rust
{{#include ../../code/examples/examples/ch15_bsn_plant_layout.rs:station}}
```

Inside `bsn!`, whitespace separates *entries*, and each entry does something to the one
entity being described. `Station { cycle_time_s: 10.0, buffer_capacity: 4 }` sets two
fields of a component. `Heating::None` adds an enum component. `template(...)` is a
function that runs at spawn time; we will come back to it. There is no `..default()`:
fields you do not mention keep their default value.

The scene is only a description. Nothing is spawned until you hand it to one of the
spawning APIs, which need the `ScenePlugin` (part of `DefaultPlugins`). The scene
plugin depends on the asset system, so a headless app needs both:

```rust
{{#include ../../code/examples/examples/ch15_bsn_plant_layout.rs:main}}
```

No window, renderer or GPU is involved: BSN is pure ECS.

### Spawning scenes

| API | Behavior |
|---|---|
| `world.spawn_scene(scene)` | resolve and spawn now; returns `Result<EntityWorldMut, _>` |
| `commands.spawn_scene(scene)` | the same as a command; returns `EntityCommands`, logs errors |
| `world.queue_spawn_scene(scene)` / `commands.queue_spawn_scene(scene)` | wait until the scene's asset dependencies are loaded, then spawn |
| `spawn_scene_list(list)` | several root entities at once |
| `scene_fn.spawn()` | a system that spawns the scene (for `Startup`) |
| `entity.apply_scene(scene)` | apply a scene to an existing entity (replacing its children) |

`.spawn()` comes from the `SpawnSystem` and `SpawnListSystem` traits, implemented for
any function that returns a scene or scene list: `.add_systems(Startup, plant.spawn())`
in the code above is all it takes to spawn the plant at startup.

### Patching and composition

The most important idea in BSN is that every entry is a **patch**. Writing
`Station { cycle_time_s: 4.0 }` does not mean "insert this `Station`"; it means "set
`cycle_time_s` to 4.0 on whatever `Station` this entity ends up with". Patches are
applied in order, starting from the type's default. Including another scene with `@`
applies all of *its* patches at that position:

```rust,ignore
bsn! {
    @station()                    // Station { cycle_time_s: 10.0, buffer_capacity: 4 }
    Station { cycle_time_s: 4.0 } // -> Station { cycle_time_s: 4.0, buffer_capacity: 4 }
}
```

Order matters: a patch written *before* `@station()` would be overwritten by it. This
is inheritance by composition: `station()` is the base, each use site layers its
differences on top. Only after all patches are applied is each component built and
inserted, so the entity is spawned with a single archetype move, no matter how many
layers contributed.

What can be patched? BSN needs, for each component type, a **template**: a value it can
modify field by field and later turn into the real component. For any type that
implements `Default + Clone`, the type is its own template (a blanket implementation
of the `Template` and `FromTemplate` traits), which is why the plain-data components in
the example derive just `Component, Default, Clone`. Enums work the same way, but since
Rust has no notion of per-variant defaults, a variant must be written out completely:
`Heating::Electric { kw: 12.5 }`, never `Heating::Electric {}`.

Values can be literals, constants, variables, function calls, or any Rust expression in
braces (`{format!("T{i}")}`), and are converted with `Into` automatically, so `Text("x")`
works for a `String` field. A component value in a variable can be inserted by just
naming the variable. One trap: a value that *looks like* a component, such as
`Some(16)`, is parsed as a nested patch of a type called `Some`, which fails to
compile. Wrap such expressions in braces: `max_characters: {Some(16)}`.

### Lists, children and relationships

`bsn!` always describes one entity. `bsn_list!` describes several, separated by `--`,
and returns a `SceneList`. The same `--` separates entities inside a relationship
list:

```rust
{{#include ../../code/examples/examples/ch15_bsn_plant_layout.rs:plant}}
```

`Children [ ... ]` spawns each entry as a child (inserting `ChildOf` on it). Any
`RelationshipTarget` works the same way (Chapter 8); the `Workcell` scene below uses
`Sensors [ ... ]` for a custom "mounted on" relationship. Inside the brackets, a `{expr}`
entry splices in a whole `SceneList` computed in Rust, such as a `Vec` of scenes.

### Names and entity references

`#Press` does two things: it adds `Name::new("Press")`, and it declares a name that
other entries of the same `bsn!` or `bsn_list!` invocation can *refer to*. That is how
`#Belt1` connects `#Press` to `#Oven` without either id being known when the scene is
written. A reference can point forward (`#Belt2` mentions `#Packer`, which is declared
later), backward, up to an ancestor or down to a descendant. In a `bsn_list!`, all
roots share one scope, so `#OvenMonitor`, a second root, can watch `#Oven` deep inside
the first root's children.

Each `bsn!` call has its own scope, so different scene functions can reuse the same
names without clashing. To pass a reference into another scene function, give the
function a parameter of type `EntityTemplate`:

```rust
{{#include ../../code/examples/examples/ch15_bsn_plant_layout.rs:conveyor}}
```

A `#Name` reference is not an `Entity`; it is an `EntityTemplate` that becomes an
`Entity` while the scene is being spawned. A component with `Entity` fields therefore
cannot use the `Default + Clone` route (`Entity` has no meaningful default). It derives
`FromTemplate` instead, which generates a companion `ConveyorTemplate` struct whose
`from` and `to` fields are `EntityTemplate`s. Here are all the components of the
example; note which ones derive `Default, Clone` and which derive `FromTemplate`:

```rust
{{#include ../../code/examples/examples/ch15_bsn_plant_layout.rs:components}}
```

You can derive both `FromTemplate` and `Default` on the same type: the derived
`FromTemplate` opts the type out of the blanket `Default + Clone` implementation, so it
wins (Bevy's own `WorldAssetRoot` derives both). If you want a dynamic name *and* a
reference, write `#Station Name({format!("Station {i}")})`: the explicit `Name` patches
over the one created by `#Station`.

### Templates: values that need the world

`Template` is the trait behind all of this. A template has one main method,
`build_template(&self, context: &mut TemplateContext) -> Result<Self::Output>`, which
receives the entity being spawned (an `EntityWorldMut`, and through it the whole
`World`) plus the table of named references. Think of a template as a constructor with
access to the spawn context. Three kinds appear in the example:

- **Entity references**, as above.
- **Asset handles.** `Handle<T>`'s template is `HandleTemplate<T>`, which can be built
  from an asset path, from an existing handle, or from an asset *value*. In a component
  that derives `FromTemplate`, a string literal in a `Handle` field means "load this
  path": `Sprite { image: "icons/press.png" }` calls `AssetServer::load` at spawn time.
  `asset_value(...)` instead adds an inline asset to `Assets<T>`; the example creates a
  `WorkInstruction` asset this way. Chapter 21 loads fonts with the path form.
- **Ad-hoc templates.** `template(|ctx| ...)` wraps a closure. The `station()` scene
  uses one to hand out inventory numbers from a `NextAssetTag` resource. Because the
  closure builds the whole value, `AssetTag` needs neither `Default` nor
  `FromTemplate`, and it cannot be patched field by field.

### Scene components and props

A plain scene function is not tied to any component. Sometimes you want the opposite
guarantee: "every entity with a `Workcell` component has the sensors and the alarm
handler". A **scene component** binds a component type to a scene:

```rust
{{#include ../../code/examples/examples/ch15_bsn_plant_layout.rs:workcell}}
```

`#[derive(SceneComponent)]` derives `Component` as well. By default the scene is
`Self::scene()`; `#[scene(WorkcellProps)]` declares that the scene function takes a
**props** struct, which must implement `Default`. Including the component with `@`
spawns the component *and* its scene: `@Workcell` uses default props,
`@Workcell { @sensors: 2, @alarm_above_c: 90.0 }` sets two props (note the `@` on the
field names), and you can mix props with ordinary fields of the component itself.

Props are evaluated immediately, when the including scene is built, so they are
arguments, not patches: they shape what the scene contains (here, how many sensors to
spawn). The scene function ran ordinary Rust (a `map` over `1..=props.sensors`) to
build the sensor list. The component itself is always inserted, even if the scene
function does not mention it, and spawning a scene component with plain
`commands.spawn(Workcell)` logs an error in debug builds, because the rest of its scene
would be missing.

How does this compare with required components (Chapter 2)? Required components are
cheap, flat and always enforced, but they cannot depend on context, cannot spawn
children and cannot be patched. Scene components are richer and heavier. Use required
components for "a `Station` always has a `Transform`", and scene components for "a
workcell is this little hierarchy".

### Observers and the Ready event

`on(...)` attaches an entity observer (Chapter 7) to the entity being described. The
`Workcell` scene attaches a handler for `OverTemperature`, so every workcell reacts to
its own alarms with no global system involved. Closures can capture variables with
`move`, as usual.

The line root in `plant()` observes `Ready`, an entity event **new in 0.20**. `Ready`
is triggered for each entity of a spawned scene *after* that entity and all of its
descendants have been spawned: children first, the root last. Compare it with the
lifecycle event `Add<Line>`, which fires when the root's components are inserted, at
which point its children do not exist yet. The example registers both. `Ready` is the
right hook for logic that needs the complete hierarchy, such as wiring up a widget's
internal parts or validating a layout.

## Putting it together: a plant layout in BSN

The main system of the example prints the spawned hierarchy, triggers an alarm on the
oven, and spawns two more stations at run time: one through a scene, one through a
plain bundle, for comparison. Its `LayoutTree` parameter is a struct that derives
`SystemParam`: it bundles the two queries and the asset collection that printing the
tree needs, so the signature stays short.

```rust
{{#include ../../code/examples/examples/ch15_bsn_plant_layout.rs:script}}
```

```text
Add<Line>: 0 children so far
Ready<LineA>: 5 children are in place

== spawned layout ==
LineA
  Press Station { cycle 4 s, buffer 4 } tag #1 (3 steps)
      T1 Sensor (alarm above 80 C)
  Oven Station { cycle 6 s, buffer 4 } heated 12.5 kW tag #2 (3 steps)
      T1 Sensor (alarm above 90 C)
      T2 Sensor (alarm above 90 C)
  Packer Station { cycle 10 s, buffer 8 } tag #3
  Belt1 Conveyor Press -> Oven, 4.5 m
  Belt2 Conveyor Oven -> Packer, 2 m
OvenMonitor Monitor watching Oven
ALARM Oven: 93.4 C

stations after runtime spawns: Press, Oven, Packer, Labeler, Wrapper
```

Reading the output from the top:

- `Add<Line>` fired before any child existed; `Ready<LineA>` fired after all five
  children (three stations, two conveyors) were in place.
- The Press is a `Workcell` with default props (one sensor), the Oven has two sensors
  and electric heating, and both got their `cycle_time_s` patched on top of the
  `station()` defaults. The Packer is a plain station: it kept the base cycle time of
  10 s and only its buffer was patched. Only the workcells have work instructions.
- Asset tags 1 to 3 were assigned by the `template(...)` closure, in spawn order.
- The conveyors and the monitor resolved their `#Name` references to the right
  entities.
- The alarm reached the observer that the `Workcell` scene attached to the Oven.
- `commands.spawn_scene(bsn! { ... ChildOf(line) })` reused `@station()` at run time;
  `ChildOf(line)` accepts a plain `Entity` variable as well as a `#Name`.

The bundle-based "Wrapper" next to the scene-based "Labeler" shows the trade-off in
miniature. The bundle is plain Rust with no new syntax, no plugin and no
`Default + Clone` requirements, and it is what you should keep using for small, flat
spawns and in performance-critical paths. The scene composes: it reused the base
station with one field changed, and it could have referenced siblings by name or
loaded assets without any extra parameters.

| | Bundles and `children![]` | BSN scenes |
|---|---|---|
| Overrides | replace whole components | patch individual fields |
| Reuse | functions returning bundles | scene functions, `@` includes, scene components |
| References | spawn in order, pass `Entity` ids | `#Name`, resolved at spawn time |
| Assets | pass `AssetServer` around | asset paths and `asset_value` in fields |
| Requirements | `Bundle` | `Default + Clone` or `FromTemplate`, `ScenePlugin` |
| Cost | lowest | resolving patches and templates at spawn |

![A bsn! block becomes a Scene value; resolving applies all patches; spawning builds each component's template with world access, inserts it, and finally triggers Ready from the leaves up.](../images/ch15-bsn-pipeline.svg)

### What about .bsn files?

BSN is designed to be an asset format too, with the same syntax as the macro (minus
arbitrary Rust expressions). **Bevy 0.20 does not ship a `.bsn` loader.** The machinery
exists: scenes can declare asset dependencies, `queue_spawn_scene` waits for them, and
the `:"path.bsn"` entry syntax includes a cached scene asset, so third-party loaders
can plug in. For data-driven layouts today, use world serialization (`.scn.ron`) for
state, glTF for 3D content, or your own RON/CSV format read by a custom asset loader
(Chapter 16) that builds scenes in code.

## Common pitfalls

- **Forgetting `#[reflect(Component)]`.** The type is registered, but
  `ReflectComponent` lookups fail, inspectors do not show it, and world snapshots
  silently leave it out. Check the type data, not just the registration.
- **Generic types are not auto-registered.** Register each instantiation you need with
  `app.register_type::<Buffer<f32>>()`.
- **Treating a dynamic value as the real type.** A deserialized value is a real value
  only if `FromReflect` succeeded; partial data, or a type registered without
  `ReflectFromReflect`, stays a `DynamicStruct` or `DynamicEnum`, and `downcast_ref` and
  `try_take` fail. Check with `try_as_reflect()`, or apply it onto a real value.
- **Unstable type paths in saved files.** Renaming a type or module breaks old files.
  Use `#[type_path = "..."]` for anything you persist.
- **`Entity` fields without `#[entities]`.** They load, but keep the ids of the old
  world, which now point at nothing or at the wrong entity.
- **Snapshotting too much.** An unfiltered `DynamicWorld::from_world` includes every
  reflected component and resource, including time and internal state. Use an
  allow-list for anything that must be loaded back.
- **BSN requirements.** A component used in `bsn!` needs `Default + Clone` or
  `FromTemplate`; one with `Entity` or `Handle` fields needs `FromTemplate`, which takes
  precedence if the type also derives `Default`.
- **Patch order.** An `@include` overwrites fields set *before* it; put overrides after
  the includes.
- **Silent command errors.** `commands.spawn_scene` logs resolution errors instead of
  returning them. In tests, prefer `world.spawn_scene`, which returns a `Result`.

## Summary

- `#[derive(Reflect)]` generates a dynamic interface to a type's data plus static
  `TypeInfo`; `#[reflect(Component, Default, ...)]` registers type data, the function
  tables that give dynamic code access to traits.
- The `AppTypeRegistry` maps `TypeId`s and type paths to registrations. With default
  features, every non-generic reflected type is registered automatically.
- `PartialReflect` covers both real values and dynamic proxies; `Reflect` means "a real
  value of one concrete type"; `FromReflect` converts between them.
- `ReflectComponent` plus `GetPath` plus `TypedReflectDeserializer` are enough to
  build an inspector that reads and edits any field of any component.
- The reflect serializers turn reflected values into RON or JSON without serde derives;
  type paths are the keys, so keep them stable.
- `DynamicWorldBuilder` snapshots chosen entities and resources (with filters) into a
  `DynamicWorld`; `write_to_world` restores it with an entity map, rewriting
  `#[entities]` fields and hierarchy links; `DynamicWorldRoot` spawns snapshot assets.
- BSN describes entities as ordered patches: `bsn!`/`bsn_list!`, `@` includes,
  `--`-separated lists, `Children [..]` and other relationships, `#Name` references.
- Templates build component values at spawn time with world access: entity references,
  asset handles, `asset_value`, `template(..)`. Scene components bind a scene (with
  props) to a component type.
- `on(..)` attaches observers inside a scene, and the new `Ready` event fires bottom-up
  once a scene's whole hierarchy exists.

## Exercises

1. **Type browser.** Extend `print_type_info` to list every registered type whose path
   starts with the example's crate name, with its kind and type data.
   *Hint:* `registry.iter()` yields every `TypeRegistration`; `type_info().type_path()`
   and `data::<ReflectComponent>()` do the rest.
2. **Undo for the inspector.** Before `set_field` applies a value, store the old value
   of the field so that a later `undo` command can restore it.
   *Hint:* `reflect_clone()` (or `to_dynamic()`) on the field gives you an owned
   `Box<dyn PartialReflect>` you can `try_apply` later.
3. **Periodic checkpoints.** Change `ch15_world_snapshot` so that the line saves a
   snapshot every 10 simulated seconds into a `Vec<DynamicWorld>`, then restore the
   second-to-last one.
   *Hint:* `write_to_world` only borrows the snapshot, so a `Vec<DynamicWorld>` is all
   you need (no `Clone` required); restore into a fresh app created with `make_app()`.
4. **A conveyor scene component.** Turn `conveyor` into a `SceneComponent` with props
   `from` and `to` (as `EntityTemplate`s) that also spawns a `Sensor` child counting
   parts.
   *Hint:* props need `Default`; use `Option<EntityTemplate>` or a placeholder
   `Entity` converted with `.into()`.
5. **Ready-based validation.** Add a `Ready` observer to `Workcell` that warns if the
   workcell ended up without a `Station`.
   *Hint:* `On<Ready>` gives you `ready.entity`; query `Has<Station>` for it.
