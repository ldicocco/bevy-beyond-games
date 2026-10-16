# Appendix F · Glossary

Short definitions of the terms used throughout this volume, with the chapter where each
is introduced or explained in depth.

**Ambiguity.** Two systems that access the same data, at least one mutably, with no
ordering between them. Their relative order is unspecified and may change from run
to run or after unrelated changes. Bevy can detect and report ambiguities. (Ch. 6)

**App.** The object that assembles an application from plugins, systems and
resources, owns the main World and the schedules, and hands control to a runner.
(Ch. 4)

**AppExit.** The message a system writes to ask the application to stop, with a
success or error code. (Ch. 1, 4)

**Archetype.** The set of all entities that have exactly the same combination of
component types. Bevy stores each archetype's table components in a table with one
column per component type. Adding or removing a component moves an entity to
another archetype. (Ch. 2, 12)

**Asset.** Data loaded (usually from a file) and shared by reference: meshes, images,
fonts, shaders, or your own types such as datasets. Stored in `Assets<T>` and referred
to by `Handle<T>`. (Ch. 16)

**AssetServer.** The resource that loads assets asynchronously from asset sources,
tracks their load state and supports hot reloading. (Ch. 16)

**BRP (Bevy Remote Protocol).** A JSON-RPC 2.0 interface, usually over HTTP, for
querying and modifying a running Bevy app from outside. (Ch. 17)

**BSN (Bevy Scene Notation).** Bevy's scene system since 0.19: the `bsn!` and
`bsn_list!` macros describe entities, components, children and observers
declaratively, as composable, patchable scenes. (Ch. 15, 21)

**Bundle.** A group of components inserted together, typically a tuple such as
`(Name::new("Oven"), Temperature(20.0))`. Since the introduction of required
components, custom bundle structs are rarely needed. (Ch. 2)

**Change detection.** Bevy's automatic tracking of when components and resources were
added or last mutably accessed, measured in ticks. Exposed through the `Added<T>` and
`Changed<T>` filters, `Ref<T>`, and `is_changed()`/`is_added()`. (Ch. 5)

**ChildOf / Children.** The built-in parent–child relationship. `ChildOf(parent)` is
stored on the child; Bevy maintains the parent's `Children` list automatically.
Despawning a parent despawns its children. (Ch. 8)

**Command / Commands.** A deferred change to the World (spawn, insert, remove,
despawn, trigger, ...). Systems queue commands through the `Commands` parameter; they
are applied later, at a sync point, so that systems can run in parallel. (Ch. 5)

**Component.** A plain Rust type attached to an entity, deriving `Component`. Holds
data, not behavior. (Ch. 2)

**Component hook.** A function registered on a component type that runs immediately
when such a component is added, inserted, discarded or removed, typically to maintain
invariants. (Ch. 7, 8)

**ComputedStates.** A state type derived automatically from one or more other states.
(Ch. 10)

**DefaultPlugins / MinimalPlugins.** Plugin groups. `MinimalPlugins` contains task
pools, time, a frame counter and a schedule runner, the minimum for a headless app.
`DefaultPlugins` adds windowing, input, rendering, UI, text, assets, logging and more.
(Ch. 4)

**Entity.** A unique identifier (an index plus a generation) for a "thing" in the
World. An entity has no data of its own; its components describe it. (Ch. 2)

**EntityEvent.** An event that targets a specific entity, so that observers attached
to that entity (and optionally its ancestors, through propagation) run when it is
triggered. (Ch. 7)

**Event.** A value that is *triggered* and handled immediately by observers, as
opposed to a message, which is buffered. (Ch. 7)

**Exclusive system.** A system that takes `&mut World` and therefore has full access
to everything. It cannot run in parallel with other systems. (Ch. 5)

**Extraction.** The step in which the render sub-app copies the data it needs from
the main World into the render world at the start of rendering a frame. (Ch. 18)

**Feathers.** Bevy's opinionated, editor-oriented widget set (`bevy_feathers`),
built on the headless widgets of `bevy_ui_widgets`. (Ch. 21)

**FixedUpdate.** A schedule that runs at a fixed simulated rate (64 Hz by default),
zero or more times per frame, to keep simulations independent of frame rate. (Ch. 9)

**Gizmos.** An immediate-mode drawing API for lines, shapes and text, redrawn every
frame; ideal for debug overlays and plots. (Ch. 19)

**GlobalTransform.** The computed, world-space transform of an entity, derived from
its `Transform` and its ancestors' transforms. (Ch. 18)

**Handle.** A reference-counted pointer to an asset. A strong handle keeps the asset
loaded. (Ch. 16)

**Local.** A system parameter, `Local<T>`, holding state private to one system that
persists between its runs. (Ch. 5)

**Message.** A value written by one system with `MessageWriter<T>` and read later by
any number of systems with `MessageReader<T>`. Messages are kept in a double buffer
and survive two buffer swaps, so every reader gets a chance to see them; each reader
tracks its own position. Before 0.17 these were called "events". (Ch. 7)

**Observer.** A system that runs in response to a triggered event or a component
lifecycle event (`Add`, `Insert`, `Discard`, `Remove`, `Despawn`), either for all
entities or for specific ones. Observers are themselves entities. (Ch. 7)

**Picking.** Determining what is under a pointer (mouse, touch, pen) and sending
pointer events such as `PointerClick` and `PointerDrag` to the entities involved.
(Ch. 22)

**Plugin.** A unit of application configuration implementing the `Plugin` trait. Its
`build` method adds systems, resources, other plugins and so on to an App. (Ch. 4)

**Query.** A system parameter, `Query<D, F>`, that gives access to the data `D` of
all entities matching the filter `F`. (Ch. 3)

**Query filter.** The second type parameter of a query, restricting which entities
match without fetching data: `With<T>`, `Without<T>`, `Added<T>`, `Changed<T>`,
`Or<...>`. (Ch. 3)

**Reflection.** Runtime type information provided by `bevy_reflect`: listing fields,
reading and writing them by name, serializing values, creating them dynamically.
Powers inspectors, scenes, the remote protocol and serialization. (Ch. 15)

**Relationship.** A link from one entity to another stored as a component (such as
`ChildOf`), whose inverse collection (such as `Children`) Bevy maintains
automatically. Custom relationships model graphs such as power grids or supply
chains. (Ch. 8)

**Render world.** The separate World, owned by the render sub-app, that holds
GPU-related data. Filled each frame by extraction. (Ch. 18)

**Required components.** Components that are automatically inserted, with default or
specified values, whenever a given component is inserted. Declared with
`#[require(...)]`. (Ch. 2)

**Resource.** A unique, global value of a given type stored in the World and
accessed with `Res<T>`/`ResMut<T>`. Since 0.19, resources are stored as components on
dedicated entities. (Ch. 5)

**Run condition.** A system that returns `bool`, attached with `run_if`, which decides
whether another system (or set) runs on a given update. (Ch. 6)

**Runner.** The function that drives an App's main loop: the winit event loop for
windowed apps, the schedule runner for headless ones, or your own. (Ch. 4)

**Schedule.** A collection of systems with ordering constraints and an executor that
runs them. `Startup`, `Update`, `FixedUpdate` and `PostUpdate` are schedules. (Ch. 4, 6)

**SceneComponent.** A component whose type is associated with a BSN scene, so that
including it in a scene with `@` spawns its whole scene (a plain `spawn` of the
component logs an error). (Ch. 15)

**Single.** A system parameter, `Single<D, F>`, for queries that must match exactly
one entity. If they do not, the system is skipped. (Ch. 3)

**Sparse set.** An alternative component storage that keeps a component outside the
archetype tables. Cheaper to add and remove frequently, slower to iterate. (Ch. 2, 12)

**State.** A value of an enum deriving `States` that represents the current mode of
the application, with `OnEnter`/`OnExit` schedules and `in_state` run conditions.
(Ch. 10)

**SubStates.** A state that only exists while a parent state has certain values.
(Ch. 10)

**Sync point.** A point in a schedule where queued commands are applied. Bevy inserts
sync points automatically between systems that need them. (Ch. 5, 6)

**System.** A function, called by Bevy, whose parameters declare the data it accesses.
(Ch. 3)

**SystemParam.** Any type that can appear as a system parameter: `Query`, `Res`,
`ResMut`, `Commands`, `Local`, `MessageReader`, `Single` and many more. You can define
your own by deriving `SystemParam`. (Ch. 3)

**SystemSet.** A label for a group of systems, used to configure ordering and run
conditions for all of them at once. (Ch. 6)

**Table storage.** The default component storage: dense columns inside archetype
tables, optimized for fast iteration. (Ch. 2, 12)

**Template.** In BSN, a value that knows how to construct a component given access to
the World and the spawn context (for example, loading an asset from a path). Types
that are `Default + Clone` act as their own templates. (Ch. 15)

**Tick.** A counter Bevy increments as systems run; change detection compares the
tick at which data last changed with the tick at which a system last ran. (Ch. 5)

**Time.** The resource with timing information. It comes in three clocks:
`Time<Real>` (wall clock), `Time<Virtual>` (pausable, scalable), `Time<Fixed>` (the
fixed timestep). Plain `Time` is the virtual clock in `Update` and the fixed clock in
`FixedUpdate`. (Ch. 9)

**Transform.** A component with an entity's position, rotation and scale relative to
its parent. (Ch. 18)

**WESL.** The extended shader language based on WGSL that Bevy 0.20 uses for its
shaders: imports, conditional compilation and constants on top of standard WGSL.
(Ch. 25)

**World.** The container of all ECS data: entities, components and resources. Each
App has a main World; the render sub-app has its own. (Ch. 2)
