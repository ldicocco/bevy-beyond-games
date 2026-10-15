The last part closes the loop between the simulated plant and the real one. In
virtual commissioning, a real controller drives the simulated plant: a soft PLC runs
its program against the twin's sensors and actuators before the line exists, and an
ESP32 runs its real firmware against them in hardware in the loop. Then the capstone
assembles the twin's version 2 from the pieces built across the volume: a refactored
core, a discrete and a physical mode, scenarios, a signal layer and the controllers
that drive it. Volume 3 starts from that twin.
