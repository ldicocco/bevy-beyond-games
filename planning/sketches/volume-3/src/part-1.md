Part I is about the tools around a Bevy application rather than the model inside it.
Volume 1 built an inspector, a dashboard, a node editor and a camera mapping by hand,
to show how each one works. Here you replace them with the crates the ecosystem
maintains: an inspector generated from reflection, docked egui workbenches, node
graphs, cameras that work with mouse and touch, input actions instead of hard-coded
keys, and the developer tools that let you look inside a running application, from a
console to schedule graphs to AI agents driving the app through the Bevy Remote
Protocol.
