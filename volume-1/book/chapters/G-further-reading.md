# Appendix G · Further Reading

This appendix collects the references that are most useful after (or alongside)
this volume, grouped by topic. The direct continuation is the rest of the course:
Volume 2, *Simulation, Physics and Devices*, and Volume 3, *Engineering Tools and
Visualization*, which have reading lists of their own. Web resources change. For
anything version-specific, the official Bevy documentation for the version you use
is the authority.

## Bevy itself

- **Bevy's website**, <https://bevy.org>. The release notes under *News* are long,
  carefully written articles that explain the motivation and usage of every major
  feature. Reading the notes for 0.17–0.20 is an excellent way to see where Bevy is
  heading.
- **Migration guides**, <https://bevy.org/learn/migration-guides/introduction/>. One
  guide per release, organized by the old API name, so they are easy to search when
  the compiler complains.
- **API documentation**, <https://docs.rs/bevy/0.20.0>. Many types carry long
  explanatory doc comments with examples; `bevy::ecs` in particular is very well
  documented.
- **The official examples**, <https://github.com/bevyengine/bevy/tree/v0.20.0/examples>.
  More than four hundred small, focused programs, kept compiling with every release.
  When you want to know how a feature is *meant* to be used, look here first.
- **Error codes**, <https://bevy.org/learn/errors/>. Bevy's runtime errors carry codes
  such as `B0002` (conflicting system parameters), each with an explanation page.
- **The unofficial Bevy Cheat Book**, <https://bevy-cheatbook.github.io>. A
  community reference with many practical recipes. Check which Bevy version a page was
  written for before copying code.
- **The source code.** Bevy is unusually readable. When documentation is not enough,
  open the crate in your Cargo registry (`~/.cargo/registry/src/...`) or on GitHub and
  read the implementation. Many explanations in this course came from doing exactly
  that.

## Rust

- *The Rust Programming Language* ("the book"), <https://doc.rust-lang.org/book/>.
- Mara Bos, *Rust Atomics and Locks* (O'Reilly, 2023): for understanding the
  concurrency primitives underneath Bevy's scheduler and task pools.

## ECS and data-oriented design

- Sander Mertens, *ECS FAQ*, <https://github.com/SanderMertens/ecs-faq>. A concise
  overview of ECS concepts and implementation strategies (archetypes, sparse sets,
  relationships) across engines.
- Richard Fabian, *Data-Oriented Design* (2018), free online at
  <https://www.dataorienteddesign.com/dodbook/>. The relational view of program state
  that underlies Chapter 1's database analogy.
- Mike Acton, *Data-Oriented Design and C++*, CppCon 2014 (talk). The classic
  argument for designing around data layout and transformations.
- Adam Martin, *Entity Systems are the future of MMOG development* (blog series,
  2007). An early, influential description of the entity-component-system pattern.

## Graphics and the GPU

- Tomas Akenine-Möller et al., *Real-Time Rendering*, 4th edition (CRC Press, 2018).
  The standard reference for how real-time renderers work.
- *Learn Wgpu*, <https://sotrh.github.io/learn-wgpu/>. A tutorial on `wgpu`, the
  graphics library underneath Bevy's renderer; useful background for Chapter 25.
- The `wgpu` project, <https://wgpu.rs>.
- The WGSL specification, <https://www.w3.org/TR/WGSL/>, and the WESL project,
  <https://wesl-lang.dev>, which defines the shader language extensions Bevy 0.20 uses.
- Leo Dorst, Daniel Fontijne and Stephen Mann, *Geometric Algebra for Computer
  Science* (Morgan Kaufmann, 2007), and Christian Perwass, *Geometric Algebra with
  Applications in Engineering* (Springer, 2009). For readers building visualizations
  of geometric and physical quantities, these show how vectors, planes, rotations and
  their algebra can be represented and drawn uniformly.

## Simulation and numerical methods

- Uri Wilensky and William Rand, *An Introduction to Agent-Based Modeling* (MIT
  Press, 2015). Methodology for the kind of models built in Chapter 11.
- W. O. Kermack and A. G. McKendrick, "A contribution to the mathematical theory of
  epidemics", *Proceedings of the Royal Society A* 115 (1927), 700–721. The origin of
  the SIR model.
- Ernst Hairer, Syvert Nørsett and Gerhard Wanner, *Solving Ordinary Differential
  Equations I: Nonstiff Problems* (Springer, 2nd ed., 1993). Everything about
  Euler, Runge–Kutta and step-size control (Chapters 9 and 20).
- Randall J. LeVeque, *Finite Difference Methods for Ordinary and Partial Differential
  Equations* (SIAM, 2007). Stability of explicit schemes such as the heat-equation
  solver in Chapter 20.
- Edward N. Lorenz, "Deterministic Nonperiodic Flow", *Journal of the Atmospheric
  Sciences* 20 (1963), 130–141. The Lorenz system of Chapter 20.
- Karl Sims, *Reaction-Diffusion Tutorial*, <https://www.karlsims.com/rd.html>. A
  clear introduction to the Gray–Scott model of Chapter 25.

## Digital twins and production systems

- Michael Grieves and John Vickers, "Digital Twin: Mitigating Unpredictable,
  Undesirable Emergent Behavior in Complex Systems", in *Transdisciplinary
  Perspectives on Complex Systems* (Springer, 2017). A frequently cited definition of
  the digital-twin concept.
- Seiichi Nakajima, *Introduction to TPM: Total Productive Maintenance* (Productivity
  Press, 1988). The origin of the OEE (overall equipment effectiveness) metric used in
  the capstone.

## Libraries mentioned in this volume

- egui, <https://github.com/emilk/egui>: the immediate-mode GUI library behind
  `bevy_egui` (Chapter 23).
- Taffy, <https://github.com/DioxusLabs/taffy>: the flexbox and grid layout engine
  inside `bevy_ui` (Chapter 21).
- JSON-RPC 2.0 specification, <https://www.jsonrpc.org/specification>: the wire
  protocol of the Bevy Remote Protocol (Chapter 17).
- glTF, <https://www.khronos.org/gltf/>: the 3D asset format Bevy loads natively.
- Tracy, <https://github.com/wolfpld/tracy>: a frame profiler that Bevy supports
  through its `trace_tracy` feature (Chapter 12).
