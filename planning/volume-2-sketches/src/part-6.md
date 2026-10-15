Part VI connects Bevy to the physical world. It starts with a model for sensors and
actuators inside the ECS that looks the same whether values come from a device, from
the simulation or from a recording. Then it goes out along the wire: industrial
protocols, ESP32 nodes running Rust firmware, Raspberry Pi gateways at the edge,
recordings that can be replayed, robots, and finally virtual commissioning, where a
real controller drives the simulated plant. Throughout, Bevy stays where it belongs:
supervising, displaying, simulating and recording, while real-time control and safety
stay in the controllers.
