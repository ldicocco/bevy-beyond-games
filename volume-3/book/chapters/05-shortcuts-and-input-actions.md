# Chapter 5 · Shortcuts and Input Actions

> [!NOTE]
> **Sketch, 15 October 2026.** Part I, fifth chapter. Builds on Volume 1, Chapters 21
> (bevy_ui, input focus and keyboard navigation) and 26 (desktop applications:
> shortcuts, several windows, settings), and on Chapters 2 and 4. Crates:
> `bevy_enhanced_input` or `leafwing-input-manager` (decision 5, still open). Bevy 0.20
> status: `bevy_enhanced_input` 0.27.0 supports 0.20 (released 14 October);
> `leafwing-input-manager` has 0.20 support only on its main branch (0.21.0 targets
> 0.19). Plan: Sections 5.2, 10 and 13.

Every tool in Volume 1 read its keys directly, and Volume 2's twin still does. The CSV
viewer of Volume 1, Chapter 26 checks `ButtonInput<KeyCode>` for `G`, `C` and `V`; the
twin's dashboard pauses when `KeyCode::Space` is pressed. That is the right amount of
machinery for an example, and it fails in predictable ways as a tool grows. The viewer
copies on C and cannot tell C from Ctrl+C, so a second command on Ctrl+C would fire
both. A Space typed into a search field pauses the line, unless every such system
remembers to ask egui first. A user who wants F5 to step the simulation has to ask for a
new build. And nothing in the program can answer the simplest question an operator asks:
which key does what?

*Input actions* separate what the user wants from how they ask for it. An action is a
named intent of the application: pause, step, acknowledge the alarm, frame the
selection, save the scenario. Bindings connect keys, buttons and chords to actions,
and they are data, so they can be changed, saved, displayed in a menu and checked for
conflicts. Systems read the action and never see the key. Bevy 0.20 has no built-in
action mapping, so this is a gap the ecosystem fills.

Two crates fill it, with different models. `leafwing-input-manager` keeps the state of
every action in a component that your systems poll, much like `ButtonInput`.
`bevy_enhanced_input` describes contexts, actions and bindings as components and
entities, and reports what happens through observers, much like the entity events of
Volume 1, Chapter 7. This chapter builds one set of operator shortcuts with input
actions and compares the two crates on it.

**In this chapter you will learn:**
- how keys, actions and commands relate, and why a command should not care what
  triggered it
- what a tool needs from input mapping: chords, contexts, focus, rebinding, display
- how `leafwing-input-manager` and `bevy_enhanced_input` model actions, and how they
  differ
- how to make the same key mean different things in the 3D view, a table and a text
  field
- how to let users rebind shortcuts and keep their choices in settings
- how to test input without a keyboard

## Keys, actions and commands

There are three layers between a finger and a change in the model. A physical input
(the Space key, a mouse button, a chord such as Ctrl+S) is what the hardware reports.
An action (pause) is what the user means. A command (set the next run state to
`Paused`) is the code that does it. Volume 1's twin already got the last layer right:
its dashboard buttons write `NextState<SimState>` and `SimSpeed`, never the widgets, so
the dashboard stays correct "whoever changes the model, whether the Space key, a test,
or a BRP client" (Volume 1, Chapter 27). Volume 2's twin keeps the rule and moves the
command's target: the run state lives on the line entity, and `SimState` follows it
(Volume 2, Chapter 20).

Input actions make the first layer data. Together with the second, they give one
command several triggers: a shortcut, a toolbar button, a console command (Chapter 6)
and a BRP method (Volume 1, Chapter 17). Write the command once; let each front end
name it.

## What a tool needs from input mapping

Plan:
- Chords with modifiers (Ctrl+S, and Cmd+S on macOS), without the plain key firing too.
- Contexts: the same key means different things in the 3D view, the node graph
  (Chapter 3), a table and a modal dialog; a text field takes all keys.
- Focus: egui reports when it wants the keyboard (`EguiWantsInput`, Volume 1, Chapter
  23); bevy_ui keeps an `InputFocus` (Volume 1, Chapter 21).
- Several windows: `ButtonInput` is global (Volume 1, Chapter 26).
- Holds and repeats: step once on a press, continuously while held.
- Rebinding, saving the bindings, and showing them next to menu entries.
- Tests that press keys without a keyboard.

## leafwing-input-manager

Plan:
- An enum of actions derives `Actionlike`; `InputManagerPlugin::<A>` registers it.
- An `InputMap<A>` component holds the bindings (many to many); an `ActionState<A>`
  component holds the current state, which systems poll (`just_pressed` and the like).
- Chords with `ButtonlikeChord`; `ClashStrategy` decides what happens when Ctrl+S and
  S are both bound.
- An input-mocking API for tests; serializable types (check whether `InputMap` itself
  serializes for settings).
- Mental model: `ButtonInput`, one level up.

## bevy_enhanced_input

Plan:
- `EnhancedInputPlugin`. A context is an ordinary component, registered with
  `add_input_context::<C>()`; it groups the actions active while it is present.
- An action is an entity with an `Action<A>` component, where `A` derives `InputAction`
  with `#[action_output(bool)]` (or `f32`, `Vec2`, `Vec3`); `ActionOf<C>` links it to
  its context. A binding is an entity with a `Binding`, linked with `BindingOf`. Both
  are relationships (Volume 1, Chapter 8).
- Conditions (`Down` by default, `Hold`, `HoldAndRelease`, and modules for press,
  release, tap, pulse, chord and blocking; check the type names) and modifiers (dead
  zone, scale, negate) shape the raw input.
- Observers receive `Start<A>`, `Fire<A>` and `Complete<A>` (Volume 1, Chapter 7).
- `ContextPriority` orders contexts; `ContextActivity` switches one off; `ActionSettings`
  controls whether an action consumes its input; `ModKeys` for modifier keys;
  `ActiveInStates` ties a context to a state (Volume 1, Chapter 10); `ActionMock` for
  tests.
- Mental model: input as entity events.

## The two side by side

| Question | `leafwing-input-manager` | `bevy_enhanced_input` |
|---|---|---|
| Reading an action | poll `ActionState<A>` | observe `Start`, `Fire`, `Complete`, or query `Action<A>` |
| Where bindings live | an `InputMap<A>` component | `Binding` entities related to action entities |
| Contexts | per entity and action type (check) | context components with priority and activity |
| Conflicts | `ClashStrategy` | priority and input consumption |
| Tests | input mocking | `ActionMock` |
| Bevy 0.20 | main branch only | 0.27.0, released |

Plan:
- Criteria the chapter states openly: release record for the last Bevy versions,
  observers or polling, how each fits a workbench of contexts, and how much code the
  same shortcut set needs in each.

## Contexts in a workbench

A workbench (Chapter 2) makes contexts concrete. Delete removes a node in the graph
editor and does nothing in the 3D view; Ctrl+C copies rows in the table and the
selection in the graph; Enter confirms a dialog and nothing else while the dialog is
open. A few shortcuts are global, such as Ctrl+S and the pause key, but even those must
be quiet while the user types into a text field, because a Space in a search box should
never pause a running line.

Plan:
- The active context follows the focused tab of the workbench; a modal dialog pushes a
  context with the highest priority; egui's keyboard focus switches the global context
  off.
- Camera bindings (Chapter 4) become actions of the scene context: orbit and pan
  buttons, modifier keys, view shortcuts.

## Rebinding and showing shortcuts

Plan:
- Bindings stored with `bevy_settings` (Volume 1, Chapter 26), with defaults in code.
- A rebinding dialog: wait for the next chord, check it against existing bindings in
  the same and in global contexts, confirm.
- Labels: `KeyCode` names a key's position, not its printed letter (check what Bevy
  0.20 offers for layout-aware labels); Cmd or Ctrl by platform.
- Menus and tooltips show the current binding next to each command.

## Testing input

Plan:
- Headless tests in an `App` stepped by hand (Volume 1, Chapter 14, level 3): mock an
  action, step, assert on the run state.
- From outside: `bevy_brp_extras` sends real key presses through BRP (Chapter 6), so an
  end-to-end test also covers the bindings.

## The example

Plan:
- `ch05_operator_keys` (window): the production cell in a small workbench with actions
  for pause, step, speed up and down, frame selection, acknowledge alarm, save (Ctrl or
  Cmd+S) and copy rows; contexts for the scene, the table and text fields; a rebinding
  dialog whose result survives a restart.
- `ch05_action_tests` (headless): tests that pause toggles the run state, that a Space
  typed while a text field has focus does not, and that Ctrl+S does not trigger S.
- If both crates stay in the chapter: the same shortcut set as
  `ch05_operator_keys_leafwing`, for the comparison.

## The twin, version 2

Plan:
- Replaces the hard-coded keys that Volume 2's twin keeps from Volume 1 (Space
  pauses) with input actions in `twin2-workbench` (plan Section 9.2); Chapter 15
  assembles them with the other tools.
- One command layer shared by shortcuts, toolbar, console commands and BRP methods
  (Chapter 6).
- The camera's bindings from Chapter 4 as actions; all bindings in the twin's settings.

## When not to use an input crate

Plan:
- A demo or a headless tool with three keys: Volume 1's direct reads are clearer.
- Keyboard navigation between widgets: `TabNavigationPlugin` (Volume 1, Chapter 21)
  already does it; do not rebuild it with actions.
- Text editing: egui and the `TextInput` widget handle their own keys.
- Commands that act on real equipment: no single-key shortcuts. Starting a conveyor in
  the plant needs a confirmation, not a key that can be pressed by accident (Volume 2,
  Chapter 6).

> [!IMPORTANT]
> **Open questions.** Decision 5 (plan Section 13) is still open: which crate the
> chapter and the twin use. `bevy_enhanced_input` has released 0.20 support,
> `leafwing-input-manager` has not, and plan Section 10 counts this chapter as ready
> only if decision 5 picks `bevy_enhanced_input`. Settle it with the criteria above,
> after building the example's shortcut set with both. Verify `bevy_enhanced_input`
> 0.27's API closely: it changed a lot between releases (its `actions!` and `bindings!`
> macros are now deprecated), and the condition type names need checking. Check how each
> crate respects egui's keyboard focus and whether bindings serialize for settings.
> `leafwing-input-manager` has until Volume 3's cutoff in spring 2027 (decision 29) to
> release. Fallback: if the chosen crate has no release for Bevy 0.20 at the cutoff, use
> the other one, or present only the released crate.
