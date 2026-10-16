# Bevy 0.20 Cheat Sheet

A compact reference for the APIs used throughout this volume. Every snippet below is
an excerpt of `code/examples/examples/appendix_b_cheat_sheet.rs`, a single file that
compiles against Bevy 0.20 and runs its headless parts (including the assertions in
the testing section) with `cargo run --example appendix_b_cheat_sheet`. The chapter
references point to the full explanations.

## Imports that are not in the prelude

`use bevy::prelude::*;` covers most of the API. These are the items from the cheat
sheet that need their own `use`:

| Item | Path |
|---|---|
| `StatesPlugin` (with `MinimalPlugins`) | `bevy::state::app::StatesPlugin` |
| `ScheduleLabel` derive | `bevy::ecs::schedule::ScheduleLabel` |
| `run_system_once` | `bevy::ecs::system::RunSystemOnce` (trait) |
| `on_timer` and other time conditions | `bevy::time::common_conditions` |
| `TimeUpdateStrategy` | `bevy::time::TimeUpdateStrategy` |
| `HookContext`, `DeferredWorld` | `bevy::ecs::lifecycle`, `bevy::ecs::world` |
| `bail!`, `ensure!` | `bevy::ecs::{bail, ensure}` |
| `AssetLoader`, `LoadContext`, `Reader` | `bevy::asset::{AssetLoader, LoadContext, io::Reader}` |
| headless widgets (`Button`, `Activate`, `Slider`, ...) | `bevy::ui_widgets` |
| `PanOrbitCamera`, `DefaultPanOrbitCameraPlugins` | `bevy::camera_controller::pan_orbit_camera::prelude` |
| `RemotePlugin`, `RemoteHttpPlugin` | `bevy::remote`, `bevy::remote::http` |
| task helpers (`check_ready`, `block_on`) | `bevy::tasks::futures`, `bevy::tasks` |
| `Ready` (BSN), `ScenePlugin` | `bevy::scene` |

## App and plugins (Chapter 4)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:app}}
```

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:plugin}}
```

`MinimalPlugins` = task pools, frame counter, time and a schedule runner that loops
without pausing. Slow it down with
`MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_secs_f64(1.0 / 60.0)))`.
Stop an app by writing `AppExit::Success` with a `MessageWriter<AppExit>`.

Main schedules, in order: `PreStartup`, `Startup`, `PostStartup` once; then on every
update `First`, `PreUpdate`, `StateTransition`, `RunFixedMainLoop` (which runs
`FixedUpdate` zero or more times), `Update`, `SpawnScene`, `PostUpdate`, `Last`.

## Components and resources (Chapters 2, 5)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:components}}
```

## Spawning and commands (Chapters 2, 5, 8)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:spawn}}
```

Commands are queued and applied at the next sync point. `EntityCommands::insert` on
a despawned entity panics by default; `despawn` and `remove` only warn; the `try_*`
variants are silent.

## Queries (Chapter 3)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:queries}}
```

| Query data | Meaning |
|---|---|
| `&T` / `&mut T` | read / write component `T` (entity must have it) |
| `Option<&T>` | `Some` if present; does not restrict matching |
| `Has<T>` | `bool`: is `T` present? |
| `Entity` | the entity's ID |
| `Ref<T>` | read `T` plus its change ticks (`is_added()`, `is_changed()`) |
| `(A, B, ...)` | several of the above |

| Query filter | Meaning |
|---|---|
| `With<T>` / `Without<T>` | entity has / lacks `T` (no data access) |
| `Added<T>` / `Changed<T>` | `T` added / mutably accessed since the system last ran |
| `Or<(F1, F2)>` | any of the filters |
| `(F1, F2)` | all of the filters |

Useful methods: `iter`, `iter_mut`, `get(e)`, `get_mut(e)`, `get_many([a, b])`,
`single()` (returns `Result`), `iter_combinations()`, `par_iter_mut()`,
`iter_many(list).matched()`, and on `ChildOf`/`Children` queries `iter_ancestors(e)`
and `iter_descendants(e)`.

## System parameters (Chapters 3, 5)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:params}}
```

Other parameters you will meet: `Single<D, F>` (exactly one match, otherwise the
system is skipped), `Populated<D, F>` (at least one match), `If<P>` (skip instead of
failing when `P` is unavailable), `MessageReader<T>`, `MessageMutator<T>`,
`RemovedComponents<T>`, `ParamSet<(...)>`, `NonSend<T>`, `Gizmos`, `AssetServer` via
`Res<AssetServer>`.

## Scheduling: sets, ordering, run conditions (Chapter 6)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:schedule}}
```

| Tool | Use |
|---|---|
| `.chain()` | run a tuple of systems (or sets) in order |
| `.chain_weak()`, `.before_weak()`, `.after_weak()` | order only where data access conflicts (0.20) |
| `.before(x)`, `.after(x)` | pairwise ordering |
| `.in_set(S)`, `configure_sets` | order and configure groups |
| `.run_if(cond)` | skip unless the condition returns `true` |
| `and_then`, `or_else`, `nand_then`, `nor_else`, `xor`, `not(..)` | combine conditions |
| `schedule.set_executor(SingleThreadedExecutor::new())` | strictly sequential execution |

Built-in conditions include `resource_exists::<R>`, `resource_changed::<R>`,
`resource_added::<R>`, `any_with_component::<T>`, `on_message::<M>`, `in_state(S)`,
`state_changed::<S>` and `on_timer(duration)`.

## Change detection (Chapter 5)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:change_detection}}
```

Any mutable dereference of `Mut<T>`/`ResMut<T>` marks the value as changed, even if
the value stays the same. Use `set_if_neq`, `bypass_change_detection()`, or compare
with a copy in a `Local<T>`.

## Messages, events and observers (Chapter 7)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:messages}}
```

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:observers}}
```

| | Messages | Events + observers |
|---|---|---|
| Derive | `Message` | `Event`, `EntityEvent` |
| Send | `MessageWriter::write` | `commands.trigger(..)` |
| Receive | `MessageReader::read` in any system | `On<E>` in an observer |
| Timing | buffered, read when the reader runs | handled right after the trigger is applied |
| Good for | streams, many per frame, batch processing | reactions, rare events, per-entity handlers |

Lifecycle observers: `On<Add<T>>`, `On<Insert<T>>`, `On<Discard<T>>`,
`On<Remove<T>>`, `On<Despawn<T>>`. Hooks: `#[component(on_add = f)]`, `on_insert`,
`on_discard`, `on_remove`, `on_despawn`.

## Relationships (Chapter 8)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:relationships}}
```

## States (Chapter 10)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:states}}
```

`set` re-enters the same state (running `OnExit`/`OnEnter` again);
`set_if_different` does not. Also: `OnTransition { exited, entered }`, `SubStates`
with `#[source(Parent = Parent::A)]`, `ComputedStates`, `DespawnOnEnter`.

## Time (Chapter 9)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:time}}
```

`Time<Real>` is the wall clock, `Time<Virtual>` can be paused and scaled (and is
clamped by `max_delta`, 250 ms by default), `Time<Fixed>` drives `FixedUpdate`
(64 Hz by default). For tests and fast-forward runs, insert
`TimeUpdateStrategy::ManualDuration(..)`.

## Errors (Chapter 14)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:errors}}
```

`Result` in the prelude is `Result<T = (), E = BevyError>`. Errors default to
`Severity::Panic`; downgrade a single result with `.warn()`, `.info()` or `.ignore()`,
or install a different `FallbackErrorHandler`.

## Assets (Chapter 16)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:assets}}
```

Load with settings through `asset_server.load_builder().with_settings(..).load(path)`.
Hot reloading needs the `file_watcher` feature.

## Reflection and BSN (Chapter 15)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:reflect}}
```

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:bsn}}
```

In BSN, `@name()` includes another scene, `#Name` names an entity (and lets you refer
to it elsewhere in the scene), `Children [ a -- b ]` lists children separated by
`--`, `on(|e: On<E>| ..)` attaches an observer, and `{expr}` embeds a Rust
expression. Components used in BSN must be `Default + Clone` (or derive
`FromTemplate`).

## Rendering and gizmos (Chapters 18–20)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:rendering_3d}}
```

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:rendering_2d}}
```

`MeshPickingPlugin` is not part of `DefaultPlugins`; sprite and UI picking are (sprites
need a `Pickable` component). Pointer events: `PointerOver`, `PointerOut`,
`PointerPress`, `PointerRelease`, `PointerClick`, `PointerDragStart`, `PointerDrag`,
`PointerDragEnd`, `PointerDragDrop` and more, each with `entity` and `pointer.position`.

## UI (Chapter 21)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:ui}}
```

Units: `px(..)`, `percent(..)`, `vw(..)`, `vh(..)`, `em(..)`, `rem(..)`. Interaction
state: `Hovered` and `Pressed` components (the old `Interaction` is deprecated).
Widgets report changes with `ValueChange<T>` events and activation with `Activate`.

## Remote protocol (Chapter 17)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:remote}}
```

```sh
curl -s -X POST http://127.0.0.1:15702 -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"world.query","params":{"data":{"components":["bevy_ecs::name::Name"]}}}'
```

## Testing (Chapter 14)

```rust
{{#include ../../code/examples/examples/appendix_b_cheat_sheet.rs:testing}}
```
