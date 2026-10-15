Part I builds the mental model that everything else rests on. You will start with
the World, the in-memory database of entities and components, and drive it by hand
without any framework. Then you add systems and queries, the App with its plugins and
schedules, resources, commands and change detection. After that you learn to control
ordering and parallelism, and to communicate between systems with messages, events and
observers. The part ends with relationships and hierarchies, time and the fixed
timestep, and state machines.

Almost every example in this part is headless: a few hundred lines of Rust that print
their results and exit. That is deliberate. Without graphics in the way, you can see
exactly what the ECS does, and every program here can run in a test, on a server or
in a batch job.
