# Reading Older Bevy Code

Most Bevy material you will find online was written for an older version: blog posts,
videos, answers on forums, open-source projects, perhaps your own earlier code. The
concepts carry over, but names and signatures change with every release, and
copying a snippet written for Bevy 0.14 into a 0.20 project usually produces a wall
of compiler errors.

This appendix is a translation guide. It shows how to recognize which version a piece
of code targets, maps the most common old idioms to their Bevy 0.20 equivalents, and
ends with a strategy for migrating a real project. The version in parentheses is the
release in which the change happened. When you need the full details of one change,
the official migration guide for that release (see Appendix G) is the authority.

## Which version is this code for?

Look at `Cargo.toml` first. If that is not available, a few idioms date code
reliably:

| If you see... | the code is probably for |
|---|---|
| `SpriteBundle`, `PbrBundle`, `Camera3dBundle`, `NodeBundle`, `TextBundle` | 0.14 or older |
| `Color::rgb(...)`, `Style { .. }` as a separate component | 0.13 / 0.14 or older |
| `Parent`, `despawn_recursive()`, `query.get_single()` | 0.15 or older |
| `EventReader<T>`, `EventWriter<T>`, `Trigger<OnAdd, T>` | 0.16 or older |
| `On<Add, T>`, `TextFont { font_size: 20.0, .. }`, `DynamicScene` | 0.17 or 0.18 |
| `bsn!`, `FontSize::Px(..)`, `DynamicWorld`, but `On<Add, T>` | 0.19 |
| `On<Add<T>>`, `PointerClick`, `.wesl` shaders, `set_if_different` | 0.20 |

## Spawning: from bundles to required components

The single biggest change for readers of old tutorials happened in **0.15**. Bevy used
to provide *bundle structs* that grouped all the components needed for a feature:

```rust,ignore
// Bevy 0.14 and older
commands.spawn(PbrBundle {
    mesh: meshes.add(Cuboid::default()),
    material: materials.add(Color::srgb(0.8, 0.2, 0.2)),
    transform: Transform::from_xyz(0.0, 0.5, 0.0),
    ..default()
});
```

Since 0.15, components declare their own dependencies with **required components**,
and you spawn just the components you care about:

```rust,ignore
// Bevy 0.15 and newer
commands.spawn((
    Mesh3d(meshes.add(Cuboid::default())),
    MeshMaterial3d(materials.add(Color::srgb(0.8, 0.2, 0.2))),
    Transform::from_xyz(0.0, 0.5, 0.0),
));
```

The same pattern applies everywhere: `Camera2dBundle` became `Camera2d`,
`SpriteBundle` became `Sprite`, `NodeBundle` became `Node` (which also absorbed the
old `Style`), `TextBundle` became `Text`. A raw `Handle<Mesh>` is no longer a
component; wrap it in `Mesh3d` or `Mesh2d`.

## The ECS core

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| `query.single()` panics, `query.get_single()` returns `Result` | `query.single()` returns `Result`; `get_single` is gone. Use `Single<D, F>` as a parameter | 0.16 |
| systems can only return `()` | systems may return `Result` and use `?` | 0.16 |
| `Parent` component | `ChildOf(parent)` | 0.16 |
| `despawn_recursive()` | `despawn()` (children are despawned too) | 0.16 |
| `with_children(\|p\| { p.spawn(..); })` only | also `children![..]` and `related![..]` macros | 0.16 |
| `clear_children`, `remove_children`, `remove_child` | `detach_all_children`, `detach_children`, `detach_child` | 0.18 (old names removed in 0.20) |
| `Entity::index()` returning `u32`, `EntityRow` | `Entity::index()` returns `EntityIndex`; `index_u32()` for the number | 0.18 |
| `world.iter_entities()` | `world.query::<EntityRef>()` | 0.17 |
| a type deriving both `Component` and `Resource` | not allowed; resources are components on their own entities | 0.19 |
| `world.non_send_resource::<T>()` | `world.non_send::<T>()` | 0.19 |
| `schedule.set_executor_kind(ExecutorKind::SingleThreaded)` | `schedule.set_executor(SingleThreadedExecutor::new())` | 0.19 |
| exclusive systems: `&mut World` must be the first parameter | `&mut World` may appear anywhere | 0.20 |
| `Condition` trait, `RenderSet`, `TransformSystem`, `UiSystem` | `SystemCondition`, `RenderSystems`, `TransformSystems`, `UiSystems` | 0.17 |
| run-condition combinators `.and(..)`, `.or(..)`, `.nand(..)`, `.nor(..)` | `.and_then(..)`, `.or_else(..)`, `.nand_then(..)`, `.nor_else(..)`, or the `*_eager` variants | deprecated 0.19, removed 0.20 |
| `query.iter_many(list)` yields items | yields `Result`s; add `.matched()` for the old behavior | 0.20 |
| `FilteredResources` | `Query<FilteredEntityRef>` built with `QueryParamBuilder` | deprecated 0.20 |
| `DefaultErrorHandler` | `FallbackErrorHandler` | 0.19 |
| panics in systems abort the app | panics are converted to errors and passed to the fallback handler (which re-panics by default) | 0.20 |

Two behavioral changes are easy to miss because they do not cause compile errors:

- **A fresh `World` is not empty.** Resources live on entities since 0.19, so
  `world.entity_count()` and `Query<Entity>` include them. Code that assumed the first
  spawned entity is `0v0`, or that counted all entities to count "objects", needs
  adjusting.
- **Freed entity indices are not reused immediately**, in 0.19 as in 0.20. Tests
  that despawned and respawned an entity and expected to see a new generation of the
  same index no longer behave that way.

## Events, messages and observers

The vocabulary changed twice. In **0.17**, the old buffered "events" were renamed
**messages**, and the word *event* was reserved for things handled by observers. In
**0.20**, the way observers name lifecycle events changed again.

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| `#[derive(Event)] struct Reading;` (buffered) | `#[derive(Message)]` | 0.17 |
| `EventWriter<T>`, `writer.send(x)` | `MessageWriter<T>`, `writer.write(x)` | 0.17 (`send` → `write` in 0.16) |
| `EventReader<T>` | `MessageReader<T>` | 0.17 |
| `app.add_event::<T>()` | `app.add_message::<T>()` | 0.17 |
| `Events<T>` resource | `Messages<T>` | 0.17 |
| `world.send_event(x)`, `commands.send_event(x)` | `world.write_message(x)`, `commands.write_message(x)` | 0.17 |
| `RemovedComponents::events()` | `RemovedComponents::messages()` | 0.17 |
| observer parameter `Trigger<E>` | `On<E>` | 0.17 |
| `Trigger<OnAdd, T>` | `On<Add, T>` (0.17), then `On<Add<T>>` (0.20) | 0.17, 0.20 |
| `OnInsert`, `OnRemove`, `OnDespawn` | `Insert<T>`, `Remove<T>`, `Despawn<T>` | 0.17, 0.20 |
| `OnReplace` / `Replace` | `Discard<T>` (hook: `on_discard`) | 0.19 |
| `trigger.entity()` / `trigger.target()` | a field of the event, e.g. `add.entity`, for `#[derive(EntityEvent)]` types | 0.17 |
| `commands.trigger_targets(MyEvent, entity)` | `commands.trigger(MyEvent { entity })` | 0.17 |
| `On<MyEvent, MyBundle>` for custom events | an `EventPattern` type (see the 0.20 migration guide) | 0.20 |

> [!NOTE]
> If you maintain a Bevy 0.15-era project (for example a visualization tool with egui
> panels), the event/message split is usually the largest mechanical change on the
> way to 0.20. Every `EventReader`/`EventWriter` becomes a `MessageReader`/
> `MessageWriter`, and every observer's `Trigger<...>` becomes `On<...>`.

## States

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| `StateScoped(MyState::A)` | `DespawnOnExit(MyState::A)` (and the new `DespawnOnEnter`) | 0.17 |
| `next.set(s)` to the same state did nothing | it now runs `OnExit`/`OnEnter` again; use `set_if_different` to keep the old behavior | 0.18 |
| `next.set_if_neq(s)`, `commands.set_state_if_neq(s)` | `set_if_different(s)`, `set_state_if_different(s)` (no deprecated alias) | 0.20 |
| `#[states(scoped_entities)]` on the derive | not accepted anymore; state-scoped entities are always enabled | 0.20 |

## Time

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| `timer.finished()`, `timer.paused()` | `timer.is_finished()`, `timer.is_paused()` | 0.17 |
| `Time<Virtual>` speed applied after clamping to `max_delta` | `max_delta` is applied *after* `relative_speed`: very fast virtual clocks are now clamped. Raise `max_delta` for fast-forward simulations (Chapter 9) | 0.20 |
| delayed work with a `Timer` resource | `commands.delayed().secs(2.0).spawn(..)` is available | 0.19 |

## Picking, input and widgets

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| the `bevy_mod_picking` crate | built-in `bevy_picking` | 0.15 |
| `On<Pointer<Pressed>>`, `Pointer<Released>` | `Pointer<Press>`, `Pointer<Release>` (0.17), then flat events `PointerPress`, `PointerRelease` | 0.17, 0.20 |
| `On<Pointer<Click>>`, `On<Pointer<Drag>>`, ... | `On<PointerClick>`, `On<PointerDrag>`, ... | 0.20 |
| `event.pointer_location.position` | `event.pointer.position` (a `Vec2`) | 0.20 |
| `Interaction` component (`Pressed`, `Hovered`, `None`) | `Hovered` and `Pressed` components | deprecated 0.20 |
| `bevy::ui::widget::Button` | `bevy::ui_widgets::Button` | deprecated 0.20 |
| `EditableText` as a complete widget | `EditableText` (state) + `TextInput` (behavior) | 0.20 |
| features `experimental_bevy_feathers`, `experimental_ui_widgets` | `bevy_feathers`, `bevy_ui_widgets` | 0.19 |
| `UpdateNumberInput` event for Feathers number inputs | insert a `NumberInputValue` component | 0.20 |
| `InputFocus.0` | `InputFocus::get()`, `set(e, cause)`, `clear()` | 0.19 |

## Text and UI layout

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| `Text::from_section("x", TextStyle { .. })` | `Text::new("x")` with `TextFont` and `TextColor` components | 0.15 |
| `TextFont { font: Handle<Font>, font_size: f32 }` | `font: FontSource` (handle, family name or generic family), `font_size: FontSize::Px(..)` | 0.19 |
| default font size `Px(20.0)` | `TextFont::default()` uses `FontSize::Rem(1.0)` | 0.20 |
| `TextLayout::new_with_justify(..)` | `TextLayout::justify(..)` | 0.19 |
| `JustifyText` | `Justify` | 0.17 |
| `BorderRadius` component | `Node::border_radius` field (0.18); its corners are `CornerRadius` values (0.20) | 0.18, 0.20 |
| `BorderColor(c)` | `BorderColor::all(c)` | 0.17 |
| `Val::Px(10.0)`, `Val::Percent(50.0)` | still valid; newer code uses the helpers `px(10)`, `percent(50)`, plus `em`/`rem` (0.20) | — |
| `Text2d` in `bevy::text` | `bevy::sprite::Text2d` (re-exported by the prelude) | 0.17 |

## Rendering, shaders and math

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| `Color::rgb(..)` | `Color::srgb(..)` (explicit color spaces) | 0.14 |
| `Camera { hdr: true, .. }` | an `Hdr` component on the camera | 0.17 |
| `Camera { target: .. }` | a separate `RenderTarget` component | 0.18 |
| `AmbientLight` resource | `GlobalAmbientLight` resource; `AmbientLight` is a per-camera component | 0.18 |
| `gizmos.cuboid(..)` | `gizmos.cube(..)` | 0.18 |
| `Tonemapping::None` to disable the tone curve | `Tonemapping::Linear` (`None` is now a full pass-through that also skips dithering and grading) | 0.20 |
| `DirectionalLight { shadows_enabled: true, .. }` (also point and spot lights) | `shadow_maps_enabled: true` | 0.19 or earlier |
| primitives in `bevy::math::primitives` | `bevy_shape` (still in the prelude) | 0.20 |
| curves in `bevy::math::curve` | `bevy_curve` | 0.20 |
| render graph nodes: `Node`, `RenderLabel`, `add_render_graph_node` | systems added to schedules such as `Core3d`, `Core2d` | 0.19 |
| `#[derive(ExtractComponent)]` | also needs `#[extract_app(RenderApp)]`; extraction lives in `bevy_extract` | 0.20 |
| `ShaderStorageBuffer` | `ShaderBuffer` | 0.19 |
| `.wgsl` files with `#import`, `#ifdef`, `#{MATERIAL_BIND_GROUP}` | `.wesl` files with `import a::b;`, `@if(FLAG)`, `constants::NAME` | 0.20 |
| GLSL shaders | not supported anymore (WGSL/WESL or SPIR-V) | 0.20 |

## Assets, scenes and serialization

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| `Handle::Weak`, `weak_handle!`, `clone_weak()` | `Handle::Uuid`, `uuid_handle!`, `clone()` | 0.17 |
| `asset_server.load_with_settings(path, ..)` | `asset_server.load_builder().with_settings(..).load(path)` | 0.20 (old API removed) |
| `assets.get_mut(id)` returning `&mut T` | returns `AssetMut`, which only reports `Modified` when actually mutated | 0.19 |
| `DynamicScene`, `DynamicSceneBuilder`, `SceneRoot`, `ScenePlugin`, `SceneSpawner` | `DynamicWorld`, `DynamicWorldBuilder`, `WorldAssetRoot`, `WorldSerializationPlugin`, `WorldInstanceSpawner` (crate `bevy_world_serialization`) | 0.19 |
| "scene" = a serialized World | "scene" = a BSN scene (`bsn!`, `Scene`, `spawn_scene`) | 0.19 |
| BSN: `scene_fn()`, `template_value(x)`, entities separated by `,` | `@scene_fn()`, plain `x`, entities separated by `--` | 0.20 |
| `ron` re-exported by `bevy_scene`/`bevy_asset` | add `ron` as a direct dependency | 0.18 |

## Remote protocol

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| methods `bevy/query`, `bevy/get`, `bevy/insert`, `bevy/spawn`, ... | `world.query`, `world.get_components`, `world.insert_components`, `world.spawn_entity`, ... | 0.17 |
| `RemotePlugin::default().with_method(..)` | `with_method_main(..)` (or `_render` for the render world) | 0.19 |

## Ecosystem crates

| Old | Bevy 0.20 | Changed in |
|---|---|---|
| `rand` 0.8/0.9: `use rand::Rng; rng.gen()` | `rand` 0.10: `use rand::RngExt; rng.random()` (`RngCore` is now `Rng`) | Bevy 0.19 moved to rand 0.10 |
| a plugin crate for picking, an editor camera (`bevy_editor_cam`), infinite grids, settings | built into Bevy (Appendix E) | 0.15–0.20 |

## A migration strategy

When you upgrade a real project, for example a visualization tool written for Bevy
0.15, these habits make it manageable:

1. **Upgrade one release at a time.** Going from 0.15 to 0.20 in one step mixes five
   migration guides. Upgrading 0.15 → 0.16 → ... → 0.20, committing and running the
   application after each step, keeps every compiler error attributable to one
   guide.
2. **Upgrade plugins in lockstep.** Before each step, check that every third-party
   plugin has a release for the target version (Appendix E). If one does not, that
   step has to wait or the plugin has to go.
3. **Let the compiler drive.** Fix errors top to bottom, searching each unknown name
   in the migration guide. Deprecation warnings are the cheapest migrations: fix them
   while the old name still compiles.
4. **Watch for silent changes.** Some changes compile but behave differently: entity
   counting, same-state transitions, clamped virtual time, default font sizes. Read
   the release notes' sections on the features you use, not only the compiler output.
5. **Keep a safety net.** Headless tests of your simulation logic (Chapter 14) and
   automated screenshots of your views (Appendix A) turn "it compiles" into "it still
   works".
