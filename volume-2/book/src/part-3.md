Part III connects Bevy to the physical world. It starts from the signal model of
Part I, which looks the same whether values come from a device, from the simulation or
from a recording, and goes out along the wire: industrial protocols, ESP32 nodes
running Rust firmware, the terminal as a dashboard for runs on machines without a
screen, Raspberry Pi gateways at the edge, recordings that can be replayed, and
robots. Throughout, Bevy stays where it belongs: supervising, displaying, simulating
and recording, while real-time control and safety stay in the controllers.
